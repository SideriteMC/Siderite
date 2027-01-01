use super::*;

#[derive(Debug)]
struct Corners(i32);

impl DensitySampler for Corners {
    fn pointwise_inputs(&self) -> Option<Vec<&Arc<dyn DensitySampler>>> {
        Some(vec![])
    }
    fn sample_value(
        &self,
        _: &mut SamplerContext,
        [x, y, z]: [i32; 3],
    ) -> Result<f32, SampleError> {
        assert!(self.0 >= 0, "an unselected cave field was sampled");
        let n = (x * 39 + y * 17 + z * 73 + self.0 * 47).rem_euclid(113);
        Ok(match self.0 {
            0 => (n - 56) as f32 * 0.031,
            1 if y < 16 || x < -8 => -0.5,
            1 => match n % 6 {
                0 => -0.0,
                1 => 0.0,
                2 => -1.0,
                _ => (n - 56) as f32 * 0.02,
            },
            2 => (n - 84) as f32 * 0.003,
            _ => (n - 56) as f32 * 0.005,
        })
    }

    fn sample_needed(
        &self,
        ctx: &mut SamplerContext,
        dst: &mut [f32],
        volume: DensityVolume,
        needed: &[u64],
    ) -> Result<(), SampleError> {
        self.sample_volume(ctx, dst, volume)?;
        // Poison skipped corners. A mask missing even one incident vertex
        // can contaminate neighboring interpolation via zero weights.
        for (col, mask) in dst.chunks_exact_mut(volume.sizes()[1]).zip(needed) {
            for (i, v) in col.iter_mut().enumerate() {
                if mask & (1 << i) == 0 {
                    *v = f32::NAN;
                }
            }
        }
        Ok(())
    }
}

fn tree(selector: Option<f32>) -> BinarySampler {
    type Sampler = Arc<dyn DensitySampler>;
    let unary = |input, operation| Arc::new(UnarySampler { input, operation }) as Sampler;
    let binary = |left, right, operation| {
        Arc::new(BinarySampler {
            left,
            right,
            operation,
        }) as Sampler
    };
    let field = |i| {
        let sampler: Sampler = match (i, selector) {
            (1, Some(v)) => Arc::new(ConstantSampler(v)),
            (2.., Some(-1.0 | -16.0)) => Arc::new(Corners(-1)),
            _ => Arc::new(Corners(i)),
        };
        Arc::new(InterpolatedSampler::new(sampler, 4, 8).unwrap()) as Sampler
    };
    let ridges = binary(
        unary(field(3), UnaryOp::Abs),
        unary(field(4), UnaryOp::Abs),
        BinaryOp::Maximum {
            right_max: f32::INFINITY,
        },
    );
    let caves = binary(
        field(2),
        unary(ridges, UnaryOp::Multiply(1.5)),
        BinaryOp::Add,
    );
    BinarySampler {
        left: unary(field(0), UnaryOp::Squeeze),
        right: Arc::new(RangeChoiceSampler {
            input: field(1),
            min_inclusive: -16.0,
            max_exclusive: 0.0,
            when_in_range: Arc::new(ConstantSampler(64.0)),
            when_out_of_range: caves,
        }),
        operation: BinaryOp::Minimum {
            right_min: f32::NEG_INFINITY,
        },
    }
}

#[test]
fn terrain_program_matches_unfused_bulk_bits() {
    // Mixed cells and both interval boundaries, with odd/even cell counts.
    for selector in [None, Some(-1.0), Some(-16.0), Some(-0.0)] {
        let reference = tree(selector);
        let program = TerrainProgram::compile(&reference).unwrap();
        for height in [184, 224] {
            let v = DensityVolume::new([16, height, 16], [-16, -64, 32], [1; 3]).unwrap();
            let mut expected = vec![0.0; v.size()];
            let mut actual = vec![0.0; v.size()];
            reference
                .sample_volume(&mut SamplerContext::default(), &mut expected, v)
                .unwrap();
            for isa in Isa::supported_list() {
                actual.fill(f32::NAN);
                program
                    .execute(isa, &mut SamplerContext::default(), &mut actual, v)
                    .unwrap();
                for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "{isa:?} selector {selector:?} index {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn partial_cells_and_non_unit_steps_keep_the_original_sampler() {
    let reference = tree(None);
    let program = TerrainProgram::compile(&reference).unwrap();
    let mut ctx = SamplerContext::default();
    for (height, offset, step) in [
        (56, 0, 1),
        (181, 0, 1),
        (184, -1, 1),
        (184, 0, 2),
        (184, 0, 1),
    ] {
        let v = DensityVolume::new([16, height, 16], [offset, -64, 32], [1, step, 1]).unwrap();
        let mut expected = vec![0.0; v.size()];
        let mut actual = vec![0.0; v.size()];
        reference
            .sample_volume(&mut SamplerContext::default(), &mut expected, v)
            .unwrap();
        program.sample_volume(&mut ctx, &mut actual, v).unwrap();
        assert!(
            actual
                .iter()
                .zip(&expected)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
    let [volumes, total, skipped] = ctx.terrain_program_stats();
    assert_eq!(volumes, 1);
    assert!(skipped > 0 && skipped < total);
}
