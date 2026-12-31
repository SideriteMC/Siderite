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
    nbt::{Limits, Tag},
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
        let mut world = World::new(BlockStateId(0), 0);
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
        Ok(chunks)
    }

    fn batch(&self, low: i32, side: usize, start: Instant) -> (Vec<Arc<Chunk>>, Value) {
        // One ring for lighting, another for decoration that crosses an edge,
        // and a third to supply those decorators with all nine neighbours.
        let stride = side + 6;
        let workers = PerWorker::new(rayon::current_num_threads());
        let grid: Vec<_> = (0..stride * stride)
            .into_par_iter()
            .map(|i| {
                let x = low - 3 + (i % stride) as i32;
                let z = low - 3 + (i / stride) as i32;
                let p = workers.with(
                    rayon::current_thread_index().unwrap_or_default(),
                    || self.terrain.worker(),
                    |worker| self.terrain.proto(worker, x, z),
                );
                assert!(self.terrain.generated(&p), "generation failed at {x},{z}");
                Mutex::new(Some(p))
            })
            .collect();
        let proto = start.elapsed().as_secs_f64();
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
            json!({"terrain":proto,"decoration":decorated-proto,"finish":finished-decorated,
                    "light":start.elapsed().as_secs_f64()-finished}),
        )
    }

    fn run(&self, center: i32, side: usize) -> io::Result<()> {
        let low = center / 16 - side as i32 / 2;
        let start = Instant::now();
        let (chunks, mut stages) = if let Some(context) = &self.streaming {
            let chunks = self.stream(context.clone(), low, side)?;
            (chunks, json!({"stream": start.elapsed().as_secs_f64()}))
        } else {
            self.batch(low, side, start)
        };
        let lit = start.elapsed().as_secs_f64();
        let records = chunks
            .par_iter()
            .map(|chunk| {
                let root = save::encode(chunk, self.registry, &self.biomes);
                let record = ChunkRecord::from_nbt(&root, Compression::Zlib, 1, Limits::saved())?;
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

        // Reopen every file and decode every requested position outside both timers.
        let verified = regions
            .par_iter()
            .map(|(key, batch)| -> io::Result<usize> {
                let mut file = RegionFile::open_strict(path(key))?;
                assert_eq!(file.chunks().count(), batch.len());
                for (pos, expected) in batch {
                    let record = file
                        .read(*pos)?
                        .ok_or_else(|| io::Error::other("missing chunk"))?;
                    assert!(record.compressed == expected.compressed);
                    let root = record.nbt(Limits::saved())?;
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
                }
                Ok(batch.len())
            })
            .sum::<io::Result<usize>>()?;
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
                "seed":SEED,"center_blocks":[center,center],"side":side,"workers":rayon::current_num_threads(),
                "verified":verified,"regions":regions.len(),"packed_s":packed,"saved_s":saved,
                "packed_cps":verified as f64/packed,"saved_cps":verified as f64/saved,
                "mode":if self.streaming.is_some() {"stream"} else {"batch"},
                "checksum":format!("{:016x}",h.finish()),"stages_s":stages
            })
        );
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("worldgen_throughput RESOURCES [WORKERS] [--smoke] [--stream]")?,
    );
    let workers: usize = args.next().as_deref().unwrap_or("16").parse()?;
    let (mut smoke, mut stream) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--smoke" => smoke = true,
            "--stream" => stream = true,
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    if workers == 0 {
        return Err("expected positive worker count".into());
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
        SEED,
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
        terrain: Arc::new(terrain),
        light,
        registry,
        biomes,
        streaming,
    };
    bench.run(0, if smoke { 4 } else { 64 })?;
    bench.run(1_000_000, if smoke { 8 } else { 128 })?;
    Ok(())
}
