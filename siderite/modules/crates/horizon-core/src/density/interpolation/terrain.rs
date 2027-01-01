//! A compiled block-volume operation for the Overworld's final density.
//! Keep the five original coarse samplers (including their cache identities)
//! and lower just the linear upscales and the arithmetic above them.
use super::*;
use std::any::Any;

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(crate) struct TerrainProgram {
    original: BinarySampler,
    fields: [InterpolatedSampler; 5],
    params: Params,
}

#[derive(Clone, Copy, Debug)]
struct Params {
    min: f32,
    max: f32,
    inside: f32,
    scale: f32,
}

fn node<T: Any>(input: &Arc<dyn DensitySampler>) -> Option<&T> {
    input.terrain_node()?.downcast_ref()
}

fn field(input: &Arc<dyn DensitySampler>) -> Option<InterpolatedSampler> {
    let linear = node::<InterpolatedSampler>(input)?;
    (linear.cell_size == [4, 8, 4]).then(|| linear.clone())
}

impl TerrainProgram {
    pub(crate) fn compile(original: &BinarySampler) -> Option<Self> {
        let squeeze = node::<UnarySampler>(&original.left)?;
        let choice = node::<RangeChoiceSampler>(&original.right)?;
        let inside = node::<ConstantSampler>(&choice.when_in_range)?.0;
        let sum = node::<BinarySampler>(&choice.when_out_of_range)?;
        let product = node::<UnarySampler>(&sum.right)?;
        let maximum = node::<BinarySampler>(&product.input)?;
        let first = node::<UnarySampler>(&maximum.left)?;
        let second = node::<UnarySampler>(&maximum.right)?;
        let UnaryOp::Multiply(scale) = product.operation else {
            return None;
        };
        if !matches!(original.operation, BinaryOp::Minimum { .. })
            || !matches!(squeeze.operation, UnaryOp::Squeeze)
            || !matches!(sum.operation, BinaryOp::Add)
            || !matches!(maximum.operation, BinaryOp::Maximum { .. })
            || !matches!(first.operation, UnaryOp::Abs)
            || !matches!(second.operation, UnaryOp::Abs)
            || !scale.is_finite()
            || !inside.is_finite()
        {
            return None;
        }
        let fields = [
            field(&squeeze.input)?,
            field(&choice.input)?,
            field(&sum.left)?,
            field(&first.input)?,
            field(&second.input)?,
        ];
        if !fields[1..].iter().all(|field| field.pointwise_input) {
            return None;
        }
        Some(Self {
            original: original.clone(),
            fields,
            params: Params {
                min: choice.min_inclusive,
                max: choice.max_exclusive,
                inside,
                scale,
            },
        })
    }

    fn execute(
        &self,
        isa: Isa,
        ctx: &mut SamplerContext,
        output: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        let levels = volume.sizes()[1] / 8 + 1;
        let coarse = DensityVolume::new([5, levels as i32, 5], volume.minimum(), [4, 8, 4])?;
        let len = coarse.size();
        // Five 5x5 grids, one X plane and two columns of level data per field.
        ctx.with_buffer(5 * len + 35 * levels, |ctx, storage| {
            let (samples, scratch) = storage.split_at_mut(5 * len);
            let mut needed: Option<[u64; 25]> = None;
            for (i, (field, grid)) in self
                .fields
                .iter()
                .zip(samples.chunks_exact_mut(len))
                .enumerate()
            {
                if !field.samples_from_lattice(ctx, grid, coarse)? {
                    if let Some(ref mask) = needed {
                        field.input.sample_needed(ctx, grid, coarse, mask)?;
                    } else {
                        field.input.sample_volume(ctx, grid, coarse)?;
                    }
                }
                if i == 1 {
                    needed = self.cave_mask(isa, grid, levels);
                    if needed != Some([0; 25])
                        && self.needs_caves(isa, grid, output, volume, coarse)
                    {
                        if let Some(mask) = &needed {
                            let kept: u64 = mask.iter().map(|m| u64::from(m.count_ones())).sum();
                            ctx.terrain_program_stats[2] += len as u64 - kept;
                        }
                        continue;
                    }
                    // The constant branch covers the volume. Expand only land.
                    ctx.terrain_program_stats[2] += len as u64;
                    let filled = self.fields[0].fill_whole_cells_with_isa(
                        isa,
                        output,
                        volume,
                        coarse,
                        &samples[..len],
                    );
                    debug_assert!(filled);
                    UnaryOp::Squeeze.apply_bulk(output);
                    UnaryOp::Minimum(self.params.inside).apply_bulk(output);
                    return Ok(());
                }
            }
            evaluate(isa, output, samples, scratch, levels, self.params);
            Ok(())
        })
    }

    /// A corner can affect only its incident cells. Dilate uncertain selector
    /// vertices by one level/column in each direction to keep every corner
    /// of every potentially active cell, including those on the upper faces.
    fn cave_mask(&self, isa: Isa, selector: &[f32], levels: usize) -> Option<[u64; 25]> {
        if levels > 64 || !(self.params.min <= -16.0 && self.params.max >= 0.0) {
            return None;
        }
        // A deliberately narrow interval inside the constant branch. X and Z
        // use nonnegative quarter weights. At either power-of-two endpoint
        // their weighted sum is exact, so monotonicity bounds the result.
        // The Y increment is at most 1 in magnitude. At seven steps the
        // lower bound is -15 and the rounding error relative to a convex
        // blend is < 4e-6 (two rounded operations on magnitudes <= 8 and
        // the final sum), far below the 1/1024 gap to zero.
        let mut uncertain = [0; 25];
        selection::in_range_columns_simd(
            isa,
            -8.0,
            -1.0 / 1024.0,
            selector,
            levels,
            &mut uncertain,
        );
        let all = u64::MAX >> (64 - levels);
        for col in &mut uncertain {
            let bits = !*col & all;
            *col = (bits | bits << 1 | bits >> 1) & all;
        }
        let along_z: [u64; 25] = std::array::from_fn(|i| {
            let z = i % 5;
            uncertain[i] | uncertain[i - usize::from(z > 0)] | uncertain[i + usize::from(z < 4)]
        });
        let mask: [u64; 25] = std::array::from_fn(|i| {
            along_z[i] | along_z[i - 5 * usize::from(i >= 5)] | along_z[i + 5 * usize::from(i < 20)]
        });
        mask.iter().any(|&col| col != all).then_some(mask)
    }

    fn needs_caves(
        &self,
        isa: Isa,
        selector: &[f32],
        buffer: &mut [f32],
        volume: DensityVolume,
        coarse: DensityVolume,
    ) -> bool {
        let outside = |v: &f32| !(*v >= self.params.min && *v < self.params.max);
        // Any in-volume vertex outside the interval proves the branch is live.
        // Zero-weight neighbors can only change a zero sign or introduce NaN
        // there. Neither makes the test true. Exclude the three upper faces.
        let levels = coarse.sizes()[1];
        if selector
            .chunks_exact(levels)
            .enumerate()
            .any(|(i, col)| i < 20 && i % 5 < 4 && col[..levels - 1].iter().any(outside))
        {
            return true;
        }
        // Rounding between vertices can cross a threshold. Check the original
        // bulk interpolation before skipping any child.
        let filled =
            self.fields[1].fill_whole_cells_with_isa(isa, buffer, volume, coarse, selector);
        debug_assert!(filled);
        buffer.iter().any(outside)
    }
}

impl DensitySampler for TerrainProgram {
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        self.original.pointwise_inputs()
    }

    fn slab_inputs<'a>(
        &'a self,
        context: &'a SamplerContext,
        cell: [i32; 3],
    ) -> Option<Vec<&'a dyn DensitySampler>> {
        self.original.slab_inputs(context, cell)
    }

    fn cell_range(
        &self,
        context: &SamplerContext,
        cell: DensityVolume,
        memo: &mut CellRangeMemo,
    ) -> Option<Interval> {
        self.original.cell_range(context, cell, memo)
    }

    fn sample_value(&self, ctx: &mut SamplerContext, pos: [i32; 3]) -> Result<f32, SampleError> {
        self.original.sample_value(ctx, pos)
    }

    fn sample_needed(
        &self,
        ctx: &mut SamplerContext,
        output: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        self.original.sample_needed(ctx, output, volume, needed)
    }

    fn sample_volume(
        &self,
        ctx: &mut SamplerContext,
        output: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        let [sx, sy, sz] = volume.sizes();
        let [x, y, z] = volume.minimum();
        if sx != 16
            || sz != 16
            || sy <= 64
            || !sy.is_multiple_of(8)
            || volume.steps() != [1; 3]
            || x % 4 != 0
            || z % 4 != 0
            || y % 8 != 0
            || ctx.sparse
            || ctx.tiles.is_some()
            || ctx.capture.is_some()
            || ctx.mapped
        {
            return self.original.sample_volume(ctx, output, volume);
        }
        check_exact_buffer(output, volume)?;
        self.execute(Isa::detect(), ctx, output, volume)?;
        ctx.terrain_program_stats[0] += 1;
        ctx.terrain_program_stats[1] += (25 * (sy / 8 + 1)) as u64;
        Ok(())
    }
}

horizon_simd::kernel! {
    fn evaluate<'a, S: Simd>(s: S, output: &'a mut [f32], samples: &'a [f32],
        scratch: &'a mut [f32], levels: usize, p: Params) {
        let height = (levels - 1) * 8;
        let plane = 5 * levels;
        let (planes, columns) = scratch.split_at_mut(5 * plane);
        let (values, increments) = columns.split_at_mut(plane);
        for (x, strip) in output.chunks_exact_mut(16 * height).enumerate() {
            let offset = x / 4 * plane;
            for (dst, grid) in planes.chunks_exact_mut(plane).zip(samples.chunks_exact(5 * plane)) {
                let (a,b) = grid[offset..].split_at(plane);
                lerp_slice(s, dst, a, &b[..plane], (x % 4) as f32 * 0.25);
            }
            for (z, dst) in strip.chunks_exact_mut(height).enumerate() {
                let offset = z / 4 * levels;
                for (col, grid) in values.chunks_exact_mut(levels).zip(planes.chunks_exact(plane)) {
                    let (a,b) = grid[offset..].split_at(levels);
                    lerp_slice(s, col, a, &b[..levels], (z % 4) as f32 * 0.25);
                }
                // The last increment in each field is never consumed.
                compute_increments(s, &mut increments[..plane-1], values, 0.125);
                column(s, dst, values, increments, levels, p);
            }
        }
    }
}

#[inline(always)]
fn column<S: Simd>(
    s: S,
    dst: &mut [f32],
    values: &[f32],
    increments: &[f32],
    levels: usize,
    p: Params,
) {
    let lanes = S::F32_LANES;
    let one = F32::splat(s, 1.0);
    let neg_one = F32::splat(s, -1.0);
    let mut y = 0;
    loop {
        // With an odd number of cells the last AVX-512 vector overlaps by
        // one whole cell. Its ramp still starts at zero.
        let ramp = F32::load(s, &RAMP_CELL8[y % 8..]);
        let expand = |field: usize| {
            let offset = field * levels + y / 8;
            F32::load_repeat8(s, &values[offset..])
                + F32::load_repeat8(s, &increments[offset..]) * ramp
        };
        let v = expand(0);
        let hi = v
            .le(one)
            .select(v, v.eq(v).select(one, F32::splat(s, f32::NAN)));
        let c = v.lt(neg_one).select(neg_one, hi);
        let land = c / F32::splat(s, 2.0) - ((c * c) * c) / F32::splat(s, 24.0);
        let selector = expand(1);
        let inside = selector.ge(F32::splat(s, p.min)) & selector.lt(F32::splat(s, p.max));
        let constant = F32::splat(s, p.inside);
        let cave = if inside.all() {
            constant
        } else {
            let a = expand(3).abs();
            let b = expand(4).abs();
            let ridge = b.gt(a).select(b, a);
            inside.select(constant, expand(2) + ridge * F32::splat(s, p.scale))
        };
        cave.lt(land).select(cave, land).store(&mut dst[y..]);
        if y + lanes == dst.len() {
            break;
        }
        y = (y + lanes).min(dst.len() - lanes);
    }
}
