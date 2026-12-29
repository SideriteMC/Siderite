use super::*;

/// #18: a glide may start in lava and flies on in it; water still bars the
/// start. (Vanilla Player.tryToStartFallFlying bars every liquid and
/// LivingEntity.travel prefers fluid travel; lava is the exception here.)
#[test]
#[ignore = "daily"]
fn a_glide_starts_in_lava_but_not_in_water() {
    let Some(v) = crate::test_fixtures::vanilla() else {
        return;
    };
    let (assets, render, binding, resources) = (&v.assets, &v.render, &v.collision, &v.motion);
    for (fluid, starts) in [("minecraft:lava", true), ("minecraft:water", false)] {
        let mut scene = World::test_scene(assets, render, 3).unwrap();
        let state = assets.registry.default_state(fluid).unwrap();
        for x in 19..=21 {
            for y in 3..=7 {
                for z in 19..=21 {
                    scene.set(x, y, z, state).unwrap();
                }
            }
        }
        let mut player = PlayerMotion::new(resources, Vec3::new(20.5, 4.0, 20.5)).unwrap();
        player.glider = true;
        let mut w = MotionWorld {
            tag_items: None,
            block_registries: None,
            loop_context: crate::test_resources::server_loop_context(),
            damage_hooks: &crate::health::DamageHooks::NONE,
            entities: &[],
            player: &mut player,
            scene: &mut scene,
            assets,
            collision_binding: binding,
            resources,
            health: &resources.health,
        };
        w.player_movement_tick([0.0, 0.0], true).unwrap();
        assert_eq!(w.player.fall_flying, starts, "{fluid}");
    }
}

/// #18: LivingEntity.travel in lava while gliding is the glide's own
/// movement (updateFallFlyingMovement), not lava travel's drag.
#[test]
#[ignore = "daily"]
fn a_glide_in_lava_travels_like_a_glide() {
    let Some(v) = crate::test_fixtures::vanilla() else {
        return;
    };
    let (assets, render, binding, resources) = (&v.assets, &v.render, &v.collision, &v.motion);
    let mut scene = World::test_scene(assets, render, 2).unwrap();
    let lava = assets.registry.default_state("minecraft:lava").unwrap();
    for x in 19..=21 {
        for y in 39..=41 {
            for z in 19..=21 {
                scene.set(x, y, z, lava).unwrap();
            }
        }
    }
    let mut player = PlayerMotion::new(resources, Vec3::new(20.5, 40.0, 20.5)).unwrap();
    player.glider = true;
    player.fall_flying = true;
    player.pitch = -25.3;
    player.yaw = 37.7;
    player.velocity = Vec3::new(0.4, -0.3, 1.1);
    let mut w = MotionWorld {
        tag_items: None,
        block_registries: None,
        loop_context: crate::test_resources::server_loop_context(),
        damage_hooks: &crate::health::DamageHooks::NONE,
        entities: &[],
        player: &mut player,
        scene: &mut scene,
        assets,
        collision_binding: binding,
        resources,
        health: &resources.health,
    };
    w.fluid_base_tick().unwrap();
    assert!(
        w.player.is_in_lava(),
        "the scene lava must reach the player"
    );
    w.player_travel(Vec3::ZERO).unwrap();
    assert!(w.player.fall_flying);
    // The airborne climb in a_glide_tick_matches_vanilla_to_the_bit.
    // 26.4.1 rounds the sine and cosine table indices to nearest.
    let v = w.player.velocity;
    assert_eq!(
        [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()],
        [
            0x3fd2_0768_85dc_db49,
            0xbfce_170f_dd67_2ef1,
            0x3ff1_3a5d_5426_9742,
        ],
        "glide travel in lava: {v:?}"
    );
}
