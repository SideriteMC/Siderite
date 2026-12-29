use super::*;

#[test]
fn tps_session_commands_keep_their_permissions_out_of_the_parity_tree() {
    let rules = horizon_client_core::gamerules::RuleRegistry::vanilla();
    let session = vanilla::session_dispatcher(&rules, &[]);
    assert!(vanilla::dispatcher().find("tps").is_none());
    assert!(vanilla::dispatcher().find("tpsbar").is_none());
    assert!(vanilla::release_dispatcher().find("tps").is_none());
    for permission in 0..=4 {
        let mut registry = reg();
        registry.permission = permission;
        // `/tps` is `/tick`'s permission (admins, 3).
        let parse = session.parse("tps", &registry);
        if permission < 3 {
            assert!(parse.executable().is_err(), "tps at {permission}");
        } else {
            assert_eq!(parse.executable().unwrap().1, "tps", "tps at {permission}");
        }
        // `/tpsbar` alone is everyone's toggle; naming players is not.
        let parse = session.parse("tpsbar", &registry);
        assert_eq!(
            parse.executable().unwrap().1,
            "tpsbar",
            "tpsbar at {permission}"
        );
        let parse = session.parse("tpsbar @a", &registry);
        if permission < 3 {
            assert!(parse.executable().is_err(), "tpsbar @a at {permission}");
        } else {
            assert_eq!(
                parse.executable().unwrap().1,
                "tpsbar",
                "tpsbar @a at {permission}"
            );
        }
    }
}
#[test]
fn ping_session_command_is_everyones_and_out_of_the_parity_tree() {
    let rules = horizon_client_core::gamerules::RuleRegistry::vanilla();
    let session = vanilla::session_dispatcher(&rules, &[]);
    assert!(vanilla::dispatcher().find("ping").is_none());
    assert!(vanilla::release_dispatcher().find("ping").is_none());
    for permission in 0..=4 {
        let mut registry = reg();
        registry.permission = permission;
        // `/ping` reports tab-list pings: everyone's, bare or naming players.
        let parse = session.parse("ping", &registry);
        assert_eq!(
            parse.executable().unwrap().1,
            "ping",
            "ping at {permission}"
        );
        // Naming a player works for everyone; a selector is vanilla's
        // permission-2 rule (EntityArgument), as everywhere.
        let parse = session.parse("ping Steve", &registry);
        assert_eq!(
            parse.executable().unwrap().1,
            "ping",
            "ping Steve at {permission}"
        );
        let parse = session.parse("ping @a", &registry);
        if permission < 2 {
            assert!(parse.executable().is_err(), "ping @a at {permission}");
        } else {
            assert_eq!(
                parse.executable().unwrap().1,
                "ping",
                "ping @a at {permission}"
            );
        }
    }
}
