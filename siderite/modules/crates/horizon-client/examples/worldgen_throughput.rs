//! Offline Overworld throughput. The near square is also the warm-up for the far square.
//! See docs/worldgen-throughput.md in Siderite for the workload and timing boundaries.
extern crate horizon_client_lib as horizon_client;
#[path = "../src/test_resources.rs"]
mod test_resources;

use horizon_assets::resource_source::ResourceRoot;
use horizon_client::{
    assets::Assets,
    biome::Biomes,
    blocks::BlockFacts,
    chunk::{Chunk, ColumnLayout},
    light::{self, LightTables},
    mesher::MeshTables,
    models, save,
    streaming::{Band, ChunkGenerator, Proto, Streaming, WorkerContext},
    vanillagen::{TerrainResources, VanillaTerrain},
    world::World,
};
use horizon_core::{
    nbt::{Limits, Tag, write_named_into},
    position::ChunkPos,
};
use horizon_threads::jobs::PerWorker;
use horizon_world::{
    compression::Compression,
    native_load_context::DataLoadOrigin,
    region::{ChunkRecord, RegionFile, RegionWriter},
    registry::{BlockRegistry, BlockStateId},
    worldgen::generator::GeneratorWorker,
};
use rayon::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const SEED: i64 = 114862964781274189;
type Record = (ChunkPos, ChunkRecord);

#[global_allocator]
static ALLOCATOR: horizon_threads::GameAllocator = horizon_threads::GAME_ALLOCATOR;

struct Bench {
    codec: Compression,
    tile: usize,
    seed: i64,
    terrain: Arc<VanillaTerrain>,
    light: Arc<LightTables>,
    registry: &'static BlockRegistry,
    biomes: Arc<Biomes>,
    streaming: Option<Arc<WorkerContext>>,
}

// Coordinates here refer to the upper left of each 3x3 region. To match
// Streaming::rank_band, wait for the region immediately to the west and the
// one two steps east in the preceding row. All earlier overlapping writes
// precede one of these. In the last two columns the west dependency alone
// already covers the end of the preceding row.
struct Decoration<'a> {
    terrain: &'a VanillaTerrain,
    workers: &'a PerWorker<GeneratorWorker>,
    grid: &'a [Mutex<Option<Proto>>],
    stride: usize,
    first_done: Vec<AtomicBool>,
}

impl Decoration<'_> {
    fn schedule<'s>(&'s self, scope: &rayon::ScopeFifo<'s>, x: usize, z: usize) {
        let last = self.stride - 3;
        if x > 0
            && z > 0
            && x + 2 <= last
            && !self.first_done[z * self.stride + x].swap(true, Ordering::AcqRel)
        {
            return; // The second predecessor will schedule this region.
        }
        scope.spawn_fifo(move |scope| {
            let indices: [usize; 9] =
                std::array::from_fn(|i| (z + i / 3) * self.stride + x + i % 3);
            let mut region = indices.map(|i| self.grid[i].lock().unwrap().take().unwrap());
            self.workers.with(
                rayon::current_thread_index().unwrap(),
                || self.terrain.worker(),
                |worker| self.terrain.decorate(worker, &mut region),
            );
            assert!(self.terrain.is_decorated(&region[4]), "decoration failed");
            for (i, chunk) in indices.into_iter().zip(region) {
                *self.grid[i].lock().unwrap() = Some(chunk);
            }
            if x < last {
                self.schedule(scope, x + 1, z);
            }
            if x >= 2 && z < last {
                self.schedule(scope, x - 2, z + 1);
            }
        });
    }
}

impl Bench {
    // Same sliding window and row order as /pregen, with even side lengths.
    // Hold the lit results so both modes use precisely the same save path.
    fn stream(
        &self,
        context: Arc<WorkerContext>,
        low: i32,
        side: usize,
    ) -> io::Result<Vec<Arc<Chunk>>> {
        let mut stream =
            Streaming::new(self.terrain.clone(), context, rayon::current_num_threads());
        stream.mesh = false;
        stream.radius = -1;
        let mut world = World::new(BlockStateId(0), self.seed);
        let mut chunks = Vec::with_capacity(side * side);
        let high = low + side as i32 - 1;
        for z in low..=high {
            stream.set_band(Some(Band {
                x0: low,
                x1: high,
                z0: z,
                z1: high.min(z + 1024 / side as i32 - 1),
                circle: None,
            }));
            let started = Instant::now();
            loop {
                let _ = stream.update(&mut world);
                if (low..=high).all(|x| world.chunks.get(&(x, z)).is_some_and(|c| c.lit)) {
                    chunks.extend((low..=high).map(|x| world.chunks[&(x, z)].clone()));
                    break;
                }
                if started.elapsed() > Duration::from_secs(90) {
                    return Err(io::Error::other(format!("streaming stalled at z={z}")));
                }
                stream.wait(Duration::from_millis(2));
            }
        }
        // Streaming moves block entities out of resident chunks at install.
        // Snapshot the live store exactly as a save would.
        Ok(save::chunks_with_revised_block_entities(
            &chunks,
            &world.block_entities,
            &world.block_names,
        )
        .into_iter()
        .map(Arc::new)
        .collect())
    }

    fn batch(&self, low: i32, side: usize, start: Instant) -> (Vec<Arc<Chunk>>, Value, Value) {
        // One ring for lighting, another for decoration that crosses an edge,
        // and a third to supply those decorators with all nine neighbours.
        let stride = side + 6;
        let workers = PerWorker::new(rayon::current_num_threads());
        let grid: Vec<_> = (0..stride * stride).map(|_| Mutex::new(None)).collect();
        // Keep nearby carver origins and climate samples hot on one worker.
        // Only independent terrain moves. Decoration still sees the same grid.
        let tile = self.tile.min(stride);
        let tiles = stride.div_ceil(tile);
        // A short-lived worker team draws spatially close tiles from the
        // same frontier, keeping shared origin caches within one neighbourhood.
        let mut order: Vec<_> = (0..tiles * tiles).rev().collect();
        order.sort_unstable_by_key(|&id| {
            let (x, z) = (id % tiles, id / tiles);
            std::cmp::Reverse((0..tiles.ilog2() + 1).fold(0usize, |v, b| {
                v | (((x >> b) & 1) << (2 * b)) | (((z >> b) & 1) << (2 * b + 1))
            }))
        });
        let next = std::sync::atomic::AtomicUsize::new(0);
        rayon::broadcast(|_| {
            loop {
                let Some(&id) = order.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                let left = id % tiles * tile;
                let top = id / tiles * tile;
                workers.with(
                    rayon::current_thread_index().unwrap_or_default(),
                    || self.terrain.worker(),
                    |worker| {
                        for j in (top..(top + tile).min(stride)).rev() {
                            for k in (left..(left + tile).min(stride)).rev() {
                                let x = low - 3 + k as i32;
                                let z = low - 3 + j as i32;
                                let p = self.terrain.proto(worker, x, z);
                                assert!(self.terrain.generated(&p), "generation failed at {x},{z}");
                                *grid[j * stride + k].lock().unwrap() = Some(p);
                            }
                        }
                    },
                );
            }
        });
        let proto = start.elapsed().as_secs_f64();
        let mut totals = [0.0; 5];
        let mut generated = 0;
        let (mut eligible, mut reused) = (0, 0);
        let (mut specialized, mut cave_vertices, mut skipped) = (0, 0, 0);
        for id in 0..rayon::current_num_threads() {
            workers.with_existing(id, |worker| {
                let t = worker.stage_timings();
                let [points, hits] = worker.terrain_border_samples();
                let [runs, vertices, omitted] = worker.terrain_program_stats();
                specialized += runs;
                cave_vertices += vertices;
                skipped += omitted;
                eligible += points;
                reused += hits;
                generated += t.chunks;
                for (sum, time) in
                    totals
                        .iter_mut()
                        .zip([t.biomes, t.structures, t.noise, t.surface, t.carvers])
                {
                    *sum += time.as_secs_f64();
                }
            });
        }
        assert_eq!(generated as usize, grid.len());
        let [biomes, structures, fused, surface, carvers] = totals;
        let jobs = Decoration {
            terrain: &self.terrain,
            workers: &workers,
            grid: &grid,
            stride,
            first_done: (0..grid.len()).map(|_| AtomicBool::new(false)).collect(),
        };
        rayon::scope_fifo(|scope| jobs.schedule(scope, 0, 0));
        let decorated = start.elapsed().as_secs_f64();
        let width = side + 2;
        let chunks: Vec<Chunk> = grid
            .into_par_iter()
            .enumerate()
            .filter(|(i, _)| {
                (2..stride - 2).contains(&(i % stride)) && (2..stride - 2).contains(&(i / stride))
            })
            .map(|(_, p)| self.terrain.finish(p.into_inner().unwrap().unwrap()))
            .collect();
        let finished = start.elapsed().as_secs_f64();

        let lights: Vec<_> = (0..side * side)
            .into_par_iter()
            .map(|i| {
                let first = (i / side) * width + i % side;
                let region = std::array::from_fn(|z| {
                    std::array::from_fn(|x| Some(&chunks[first + z * width + x]))
                });
                light::light_chunk(&region, &self.light, true)
            })
            .collect();
        let interior: Vec<_> = chunks
            .into_iter()
            .enumerate()
            .filter_map(|(i, c)| {
                ((1..=side).contains(&(i / width)) && (1..=side).contains(&(i % width)))
                    .then_some(c)
            })
            .collect();
        let result = interior
            .into_par_iter()
            .zip_eq(lights)
            .map(|(mut chunk, l)| {
                light::apply_lighting(&mut chunk, l);
                chunk.lit = true;
                Arc::new(chunk)
            })
            .collect();
        (
            result,
            json!({"terrain":proto,
                    "decoration":decorated-proto,"finish":finished-decorated,
                    "light":start.elapsed().as_secs_f64()-finished}),
            json!({"tile":tile,"generated":generated,"specialized_chunks":specialized,
                "cave_vertices":{"total":cave_vertices,"skipped":skipped},
                "border_samples":{"eligible":eligible,"reused":reused},"terrain_worker_s":{
                "biomes":biomes,"structures":structures,"fused":fused,"surface":surface,"carvers":carvers}}),
        )
    }

    fn run(&self, center: i32, side: usize) -> io::Result<()> {
        let low = center / 16 - side as i32 / 2;
        let start = Instant::now();
        let (chunks, mut stages, profile) = if let Some(context) = &self.streaming {
            let chunks = self.stream(context.clone(), low, side)?;
            (
                chunks,
                json!({"stream": start.elapsed().as_secs_f64()}),
                Value::Null,
            )
        } else {
            self.batch(low, side, start)
        };
        let lit = start.elapsed().as_secs_f64();
        let records = chunks
            .par_iter()
            .map_init(Vec::new, |buffer, chunk| {
                let root = save::encode(chunk, self.registry, &self.biomes);
                buffer.clear();
                write_named_into(&root, Limits::saved(), buffer).map_err(io::Error::other)?;
                let record = ChunkRecord::from_bytes(buffer, self.codec, 1)?;
                Ok((ChunkPos::new(chunk.x, chunk.z), record))
            })
            .collect::<io::Result<Vec<Record>>>()?;
        let packed = start.elapsed().as_secs_f64();

        let dir = tempfile::tempdir()?;
        let mut regions = BTreeMap::<_, Vec<_>>::new();
        for (i, (pos, record)) in records.into_iter().enumerate() {
            assert_eq!(
                pos,
                ChunkPos::new(low + (i % side) as i32, low + (i / side) as i32)
            );
            let region = pos.region();
            regions
                .entry((region.x, region.z))
                .or_default()
                .push((pos, record));
        }
        let path = |&(x, z): &(i32, i32)| dir.path().join(format!("r.{x}.{z}.mca"));
        regions
            .par_iter()
            .try_for_each(|(key, batch)| -> io::Result<()> {
                let mut file = RegionWriter::create(path(key))?;
                for (pos, record) in batch {
                    file.write(*pos, record)?;
                }
                file.finish()
            })?;
        let saved = start.elapsed().as_secs_f64();
        let bytes = regions
            .keys()
            .map(|key| std::fs::metadata(path(key)).map(|m| m.len()))
            .sum::<io::Result<u64>>()?;
        let mut digest = Sha256::new();
        for batch in regions.values() {
            for (p, r) in batch {
                digest.update(p.pack().to_le_bytes());
                digest.update((r.compressed.len() as u64).to_le_bytes());
                digest.update(&r.compressed);
            }
        }

        // Reopen every file and decode every requested position outside both timers.
        let checks = regions
            .par_iter()
            .map(|(key, batch)| -> io::Result<_> {
                let mut hash = Sha256::new();
                let mut buffer = Vec::new();
                let mut entities = 0;
                let mut file = RegionFile::open_strict(path(key))?;
                assert_eq!(file.chunks().count(), batch.len());
                for (pos, expected) in batch {
                    let record = file
                        .read(*pos)?
                        .ok_or_else(|| io::Error::other("missing chunk"))?;
                    assert!(record.compressed == expected.compressed);
                    assert_eq!(record.compression, expected.compression);
                    assert_eq!(record.timestamp, expected.timestamp);
                    let mut root = record.nbt(Limits::saved())?;
                    assert_eq!(root.tag.get("isLightOn"), Some(&Tag::Byte(1)));
                    assert_eq!(
                        root.tag.get("status"),
                        Some(&Tag::String("minecraft:full".into()))
                    );
                    let chunk = save::decode_lit(
                        &root,
                        self.registry,
                        &self.biomes,
                        ColumnLayout::VANILLA,
                        true,
                    )
                    .ok_or_else(|| io::Error::other("cannot decode lit chunk"))?;
                    assert_eq!((chunk.x, chunk.z), (pos.x, pos.z));
                    let original =
                        &chunks[((pos.z - low) as usize) * side + (pos.x - low) as usize];
                    assert_eq!(chunk.sections.len(), original.sections.len());
                    for (i, (a, b)) in chunk.sections.iter().zip(&original.sections).enumerate() {
                        assert!(
                            a.same_as(b),
                            "block, biome or light mismatch at {pos:?} section {i}"
                        );
                    }
                    // Live block entities come from a hash map. Compare the entire
                    // decoded record, ignoring only their iteration order.
                    if let Tag::Compound(fields) = &mut root.tag
                        && let Some(Tag::List(list)) = fields.get_mut(&"block_entities".into())
                    {
                        entities += list.len();
                        list.sort_by_cached_key(|tag| {
                            ["x", "y", "z"].map(|k| save::number(tag.get(k)))
                        });
                    }
                    buffer.clear();
                    write_named_into(&root, Limits::saved(), &mut buffer)
                        .map_err(io::Error::other)?;
                    hash.update(&buffer);
                }
                Ok((batch.len(), entities, hash.finalize()))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let verified: usize = checks.iter().map(|c| c.0).sum();
        let entities: usize = checks.iter().map(|c| c.1).sum();
        let mut nbt = Sha256::new();
        for (_, _, hash) in checks {
            nbt.update(hash);
        }
        assert_eq!(verified, side * side);
        // Compare terrain across schedulers independently of NBT field order.
        let hashes: Vec<_> = chunks
            .par_iter()
            .map(|c| {
                let mut h = DefaultHasher::new();
                let mut ids = [0; 4096];
                for s in &c.sections {
                    s.unpack(&mut ids);
                    ids.hash(&mut h);
                    for i in 0..64 {
                        s.biomes.get(i).hash(&mut h);
                    }
                    for i in 0..4096 {
                        h.write_u8(s.light.get(i));
                    }
                }
                h.finish()
            })
            .collect();
        let mut h = DefaultHasher::new();
        hashes.hash(&mut h);
        stages["pack"] = json!(packed - lit);
        stages["write"] = json!(saved - packed);
        println!(
            "{}",
            json!({
                "seed":self.seed,"center_blocks":[center,center],"side":side,"workers":rayon::current_num_threads(),
                "verified":verified,"regions":regions.len(),"packed_s":packed,"saved_s":saved,
                "block_entities":entities,"nbt_sha256":format!("{:x}",nbt.finalize()),"region_bytes":bytes,
                "compression":if self.codec==Compression::Lz4 {"lz4"} else {"zlib"},
                "packed_cps":verified as f64/packed,"saved_cps":verified as f64/saved,
                "mode":if self.streaming.is_some() {"stream"} else {"batch"},
                "checksum":format!("{:016x}",h.finish()),"records_sha256":format!("{:x}",digest.finalize()),
                "stages_s":stages,"profile":profile
            })
        );
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("worldgen_throughput RESOURCES [WORKERS] [--smoke | --horizonx] [--stream] [--lz4] [--tile N] [--seed N]")?,
    );
    let workers: usize = args.next().as_deref().unwrap_or("16").parse()?;
    let (mut smoke, mut stream) = (false, false);
    let mut horizonx = false;
    let mut codec = Compression::Zlib;
    let mut tile = 6;
    let mut seed = SEED;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tile" => tile = args.next().ok_or("missing tile size")?.parse()?,
            "--seed" => seed = args.next().ok_or("missing seed")?.parse()?,
            "--smoke" => smoke = true,
            "--horizonx" => horizonx = true,
            "--stream" => stream = true,
            "--lz4" => codec = Compression::Lz4,
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    if smoke && horizonx {
        return Err("choose either --smoke or --horizonx".into());
    }
    if workers == 0 || tile == 0 {
        return Err("expected positive worker count and tile size".into());
    }
    horizon_threads::jobs::configure(workers);
    rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .stack_size(8 << 20)
        .build_global()?;
    let assets = Arc::new(Assets::load(&root)?);
    let registry = assets.registry;
    let facts = BlockFacts::load(&root, registry)?;
    let resources = ResourceRoot::directory(root.clone());
    let biomes = Arc::new(Biomes::load(&resources)?);
    let item_data = test_resources::item_data(&root, DataLoadOrigin::ServerDataLoad)?;
    let terrain = VanillaTerrain::new(
        TerrainResources {
            data: None,
            dir: &root.join("worldgen"),
            registry,
            biomes: &biomes,
            item_data: &item_data,
        },
        seed,
    )?;
    let light = Arc::new(LightTables::load(&root, registry, &facts)?);
    let streaming = if stream {
        assert_eq!(
            horizon_threads::jobs::pool().threads(),
            workers,
            "check HORIZON_JOB_THREADS"
        );
        let render = Arc::new(assets.reload(&resources)?);
        let visibility = models::load_visibility(&root, registry)?;
        Some(Arc::new(WorkerContext {
            tables: Arc::new(MeshTables::new(&assets, &render, &facts, visibility, None)?),
            light: light.clone(),
            biomes: biomes.clone(),
            assets,
            render,
            hidden_states: Arc::from([]),
            part_tables: Default::default(),
        }))
    } else {
        None
    };
    let bench = Bench {
        codec,
        seed,
        tile,
        terrain: Arc::new(terrain),
        light,
        registry,
        biomes,
        streaming,
    };
    // The historical server comparison included the positive boundary.
    let (near, far) = if smoke {
        (4, 8)
    } else if horizonx {
        (65, 129)
    } else {
        (64, 128)
    };
    bench.run(0, near)?;
    bench.run(1_000_000, far)?;
    Ok(())
}
