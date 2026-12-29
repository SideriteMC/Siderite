use super::*;
use crate::motion::{MotionWorld, PlayerMotion};
use horizon_core::geometry::Vec3;

#[test]
fn vanilla_jump_in_lava_requests_one_glide_per_press() {
    let Some(v) = crate::test_fixtures::vanilla() else {
        return;
    };
    let mut scene = World::test_scene(&v.assets, &v.render, 2).unwrap();
    let lava = v.assets.registry.default_state("minecraft:lava").unwrap();
    scene.set(10, 4, 10, lava).unwrap();
    let mut player = PlayerMotion::new(&v.motion, Vec3::new(10.5, 4.0, 10.5)).unwrap();
    MotionWorld {
        tag_items: None,
        block_registries: None,
        loop_context: crate::test_resources::server_loop_context(),
        damage_hooks: &crate::health::DamageHooks::NONE,
        entities: &[],
        player: &mut player,
        scene: &mut scene,
        assets: &v.assets,
        collision_binding: &v.collision,
        resources: &v.motion,
        health: &v.motion.health,
    }
    .fluid_base_tick()
    .unwrap();
    assert!(player.is_in_lava());
    let (mut hub, _rx) = hub_with_a_guest();
    hub.guests.update(0, |g| {
        g.brand = "vanilla".into();
        g.load_timeout = 0;
        g.awaiting_teleport = None;
        g.on_ground = false;
        g.motion = Some(Box::new(player));
    });
    let input = |flags| S::PlayerInput(play::PlayerInput { flags });
    tick_packet(&mut hub, &mut scene, input(0x10));
    assert!(hub.guests[0].lava_jump);
    hub.guests.update(0, |g| g.lava_jump = false);
    tick_packet(&mut hub, &mut scene, input(0x11));
    assert!(!hub.guests[0].lava_jump, "jump is still held");
    tick_packet(&mut hub, &mut scene, input(0));
    tick_packet(&mut hub, &mut scene, input(0x10));
    tick_packet(&mut hub, &mut scene, input(0));
    assert!(hub.guests[0].lava_jump, "a short tap survives release");
    hub.guests.update(0, |g| {
        g.lava_jump = false;
        g.brand = "horizon".into();
    });
    tick_packet(&mut hub, &mut scene, input(0x10));
    assert!(!hub.guests[0].lava_jump, "Horizon sends a glide request");
}
