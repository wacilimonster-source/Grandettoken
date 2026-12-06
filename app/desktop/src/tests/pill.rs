use super::*;

#[test]
fn pill_rotation_wraps_and_follows_explicit_selection() {
    use tokenscope_core::fetch::ChannelView;
    use tokenscope_core::providers::Kind;

    let chunks = vec![
        ChannelView {
            id: "a".into(),
            name: "A".into(),
            kind: Kind::Percent,
            has_key: true,
            valid: true,
            remaining: Some(80.0),
            windows: vec![tokenscope_core::providers::Window {
                key: "monthly".into(),
                label: "周期".into(),
                percent: 20.0,
                remain_percent: 80.0,
                status: "ok".into(),
                resets_at: None,
                main: true,
            }],
            ..Default::default()
        },
        ChannelView {
            id: "b".into(),
            name: "B".into(),
            kind: Kind::Percent,
            has_key: true,
            valid: true,
            remaining: Some(20.0),
            windows: vec![tokenscope_core::providers::Window {
                key: "monthly".into(),
                label: "周期".into(),
                percent: 80.0,
                remain_percent: 20.0,
                status: "ok".into(),
                resets_at: None,
                main: true,
            }],
            ..Default::default()
        },
    ];
    let mut cfg = app_cfg();
    // 未显式选择时与原版一致：只取最紧张的一个，不再轮播全部渠道。
    let seq = crate::ui::home::pill::sequence(&chunks, None, &cfg);
    assert_eq!(seq.len(), 1);
    assert_eq!(seq[0].id, "b");
    assert_eq!(
        crate::ui::home::pill::pick(&seq, None, 3).map(|c| c.id.as_str()),
        Some("b"),
        "轮播索引要取模，不能越界"
    );

    cfg.pill_channels = vec!["a".into()];
    let seq = crate::ui::home::pill::sequence(&chunks, None, &cfg);
    assert_eq!(
        crate::ui::home::pill::pick(&seq, None, 0).map(|c| c.id.as_str()),
        Some("a"),
        "显式选择优先于自动最紧张渠道"
    );
}
