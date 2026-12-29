use super::*;

/// One viewer's `/tpsbar` offer: the title carries the 1-minute TPS, the
/// MSPT average and the viewer's ping, each coloured by its health; the
/// fill is the headroom left in the tick budget (the bar reads full while
/// ticks are cheap, empty once they fill it), and the colour the TPS tier.
pub(super) fn tps_offer(tps: f64, average_ms: f64, budget_ms: f64, ping_ms: i32) -> SentBossBar {
    let name = Text::translate_with_fallback(
        "horizon.tpsbar.title",
        "TPS: %s, MSPT: %s, Ping: %s",
        &[
            Text::colored(format_fixed(tps, 2), tps_color(tps)),
            Text::colored(
                format!("{} ms", format_fixed(average_ms, 2)),
                mspt_color(average_ms, budget_ms),
            ),
            Text::colored(format!("{ping_ms} ms"), ping_color(ping_ms)),
        ],
    );
    SentBossBar {
        id: bossbar::stable_uuid("horizon:tpsbar"),
        name: json_to_tag(&name.component()),
        progress: (1.0 - average_ms / budget_ms.max(1e-9)).clamp(0.0, 1.0) as f32,
        color: color_index(if tps >= 19.0 {
            "green"
        } else if tps >= 15.0 {
            "yellow"
        } else {
            "red"
        }),
        overlay: 0,
        darken: false,
        music: false,
        fog: false,
        scope: SentBossBarScope::Global,
    }
}
