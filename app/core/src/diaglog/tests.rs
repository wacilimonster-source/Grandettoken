use super::*;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ts-diag-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("建临时目录");
    d
}

/// 令牌摘要必须"能区分、拿不回原文"。
#[test]
fn secret_brief_is_a_digest_not_the_secret() {
    let tok = "eyJhbGciOiJIUzI1NiJ9.very-long-access-token-value-0123456789";
    let b = secret_brief(tok);
    assert!(!b.contains("eyJhbGci"), "摘要里不许出现原文:{b}");
    assert!(b.starts_with("len="), "{b}");
    assert_ne!(secret_brief("a"), secret_brief("b"), "不同令牌要能区分");
    assert_eq!(secret_brief("  "), "len=0");
    assert_eq!(secret_brief(tok), secret_brief(&format!(" {tok} ")), "前后空白不影响");
}

/// 兜底脱敏:长令牌掩掉,而路径 / 域名 / UUID 这些排查要用的不能被误伤。
#[test]
fn redact_masks_tokens_but_keeps_paths() {
    let token = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let line = format!("GET https://www.codebuddy.cn/x 带 Authorization: Bearer {token} 结束");
    let out = redact(&line);
    assert!(!out.contains("eyJhbGci"), "令牌没被掩:{out}");
    assert!(out.contains("«secret len="), "{out}");
    assert!(out.contains("https://www.codebuddy.cn/x"), "域名要留着:{out}");

    // 路径、UUID、短错误码不该被当成密钥
    for keep in [
        r"C:\Users\wacil\AppData\Local\CodeBuddyExtension\Data\Public\auth\workbuddy-desktop.info",
        "5f2b9c1e-3a4d-4c8e-9b7a-1d2e3f4a5b6c",
        "HTTP 401 code 10085",
        "D:/Programs/WorkBuddy/WorkBuddy.exe",
        // URL 路径段:真机日志里曾被误掩成 `https://api.trae.«secret len=48»`
        "https://api.trae.cn/trae/api/v2/pay/user_current_entitlement_list",
        "https://www.codebuddy.cn/v2/billing/meter/get-user-resource",
    ] {
        let got = redact(keep);
        assert!(got.contains(keep), "被误伤了:{keep} → {got}");
    }
}

/// 2026-10-21 补:JWT **天然带两个点**,旧判据("含点就当域名放过")会漏掉它。
/// 这是最关键的一条 —— 诊断日志的官方用途就是"贴给 support"。
#[test]
fn jwt_is_always_masked() {
    let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    // 单独一行(没有 Bearer 前缀 —— 旧实现只有在有前缀时才靠 KEYS 兜住)
    let out = redact(jwt);
    assert!(!out.contains("eyJhbGci"), "裸 JWT 没被掩:{out}");
    assert!(out.contains("«secret len="), "{out}");
    // 嵌在文本里也一样
    let out2 = redact(&format!("token 是 {jwt} 后面"));
    assert!(!out2.contains("eyJhbGci"), "{out2}");
}

/// 全小写的 base64url 令牌:旧判据要求"有数字或大写",这种会漏。
#[test]
fn lowercase_long_secret_is_masked() {
    let s = "abcdefghijklmnopqrstuvwxyzabcdefghijkl";
    let out = redact(s);
    assert!(!out.contains(s), "全小写长串没被掩:{out}");
}

/// 会话值:`session=<短值>` 也要掩(它可能不到 32 字符,单靠长度判据挡不住)。
#[test]
fn redact_masks_cookie_values() {
    let out = redact("凭据 cookie:session=abc123; session_2=def456 尾巴");
    assert!(!out.contains("abc123"), "{out}");
    assert!(!out.contains("def456"), "{out}");
    assert!(out.contains("«secret len=6»"), "{out}");
    assert!(out.contains("尾巴"));
}

/// JSON 形态的密钥:旧实现的 KEYS 表只认 `accesstoken=`,匹配不上 `"accessToken":"…"`。
#[test]
fn redact_masks_json_shaped_secrets() {
    for raw in [
        r#"{"accessToken":"eyJhbGciOiJIUzI1NiJ9abcdefghijk"}"#,
        r#"{"refreshToken":"r-abc-123"}"#,
        r#"{"api_key":"sk-1234567890"}"#,
        r#"{"password":"hunter2"}"#,
    ] {
        let out = redact(raw);
        assert!(out.contains("«secret len="), "JSON 形态没被掩:{raw} → {out}");
        assert!(
            !out.contains("eyJhbGci") && !out.contains("r-abc-123") && !out.contains("sk-1234567890") && !out.contains("hunter2"),
            "原值还在:{out}"
        );
    }
}

/// 查询参数形态:`?key=xxx` / `?token=xxx`。
#[test]
fn redact_masks_query_param_secrets() {
    let out = redact("GET https://x.example/v1?api_key=SECRETVALUE&page=2");
    assert!(!out.contains("SECRETVALUE"), "{out}");
    assert!(out.contains("page=2"), "非敏感的参数要留着:{out}");
}

/// 键名的大小写与分隔符不该影响识别。
#[test]
fn secret_key_names_are_normalized() {
    for raw in [
        "access_token=abcdef",
        "ACCESS-TOKEN=abcdef",
        "x-api-key: abcdef",
    ] {
        let out = redact(raw);
        assert!(!out.contains("abcdef"), "{raw} → {out}");
    }
}

/// ⚠ 2026-10-21 回归:`Authorization: Bearer <token>`。
/// 改写脱敏时,键值规则先命中了 "authorization",于是把值起点定在
/// "Bearer" 上 → 掩掉的是 "Bearer" 六个字母,**令牌原样留下**。
/// 这条是整个脱敏最常见的形状,必须钉死。
#[test]
fn authorization_bearer_token_is_masked() {
    for raw in [
        "Authorization: Bearer abc123",
        "authorization=Bearer abc123",
        "Authorization: Basic dXNlcjpwYXNz",
        "Proxy-Authorization: Bearer abc123",
    ] {
        let out = redact(raw);
        assert!(!out.contains("abc123"), "{raw} → {out}");
        assert!(!out.contains("dXNlcjpwYXNz"), "{raw} → {out}");
        assert!(out.contains("«secret len="), "{raw} → {out}");
        // 认证方案本身不是秘密,留着(看得见用的什么认证)
        assert!(
            out.to_lowercase().contains("bearer")
                || out.to_lowercase().contains("basic"),
            "认证方案要留着:{raw} → {out}"
        );
    }
}

/// 节流判据:同签名窗口内只落一次,窗口过后补"重复 N 次",签名一变立刻落。
#[test]
fn throttle_keeps_first_drop_and_flags_a_changed_state() {
    let mut seen: HashMap<String, Seen> = HashMap::new();
    let t0 = 1_800_000_000i64;
    assert_eq!(decide(&mut seen, "wb", "找不到 exe", t0), Decision::Write);
    assert_eq!(decide(&mut seen, "wb", "找不到 exe", t0 + 60), Decision::Skip);
    assert_eq!(decide(&mut seen, "wb", "找不到 exe", t0 + 120), Decision::Skip);
    // 同一签名超过窗口:补一行"重复了 2 次"
    assert_eq!(
        decide(&mut seen, "wb", "找不到 exe", t0 + REPEAT_WINDOW_SEC + 1),
        Decision::WriteAfterRepeat(2)
    );
    // 错误变了:立刻落新行
    assert_eq!(
        decide(&mut seen, "wb", "401 凭据过期", t0 + REPEAT_WINDOW_SEC + 2),
        Decision::WriteAfterRepeat(0)
    );
    // 不同 key 各自独立
    assert_eq!(decide(&mut seen, "trae", "401", t0 + 10), Decision::Write);
}

/// ⚠ 2026-10-21 补:节流的键**必须带范围**。
/// 旧实现只按 key 记,9 个渠道共用 `SEEN["channel"]` 一格 → 每个渠道都把上一个
/// 判成"状态变了" → 每 60 秒每渠道各写一行,节流等于没开。
#[test]
fn throttle_key_includes_scope() {
    let mut seen: HashMap<String, Seen> = HashMap::new();
    let t0 = 1_800_000_000i64;
    // 两个不同范围、同一个 key:第一次都该写,第二次都该被压掉
    let k1 = "fetch\u{1}channel";
    let k2 = "wb\u{1}channel";
    assert_eq!(decide(&mut seen, k1, "401", t0), Decision::Write);
    assert_eq!(decide(&mut seen, k2, "401", t0), Decision::Write);
    assert_eq!(decide(&mut seen, k1, "401", t0 + 10), Decision::Skip);
    assert_eq!(decide(&mut seen, k2, "401", t0 + 10), Decision::Skip);
    // 同一范围、同一 key、内容变了 → 立刻写(状态变化要看得见)。
    // 顺带把"被压掉了几次"一起带出来:上一个状态被压了 1 次。
    assert_eq!(
        decide(&mut seen, k1, "403", t0 + 20),
        Decision::WriteAfterRepeat(1)
    );
}

/// 落盘 + 滚动:超过上限后旧内容搬到 `.1`,新文件从空开始,总量不膨胀。
///
/// 上界说明:滚动发生在**写之前**,所以当前文件可能是"上一次的 199 字节 + 这一行",
/// 最多超出一行的量;三代合计封在 `3 * max + 一行` 之内 —— 这就是"不会写满磁盘"的
/// 硬保证,下面按它断言。
#[test]
fn append_rotates_and_keeps_size_bounded() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_test_state();
    let dir = tmpdir("rotate");
    let max = 200u64;
    for i in 0..80 {
        append_line(&dir, max, &format!("line-{i:03} 一些填充内容")).unwrap();
    }
    let cur = std::fs::read_to_string(dir.join(LOG_FILE)).unwrap();
    let mut total = cur.len() as u64;
    assert!(cur.len() as u64 <= max + 64, "当前文件超限:{}", cur.len());
    assert!(cur.contains("line-079"), "最新一行必须在当前文件里");
    for g in 1..KEEP_GENERATIONS {
        let p = dir.join(format!("{LOG_FILE}.{g}"));
        if p.exists() {
            let n = std::fs::metadata(&p).unwrap().len();
            assert!(n <= max + 64, "第 {g} 代超限:{n}");
            total += n;
        }
    }
    // 总量必须是常数级,而不是随写入次数线性增长
    assert!(
        total <= (KEEP_GENERATIONS as u64) * max + 128,
        "多代日志合计超限:{total}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 目录还没建也得能写(全新安装 / 用户删过数据目录)。
#[test]
fn append_creates_the_directory() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_test_state();
    let dir = tmpdir("mkdir").join("deep").join("nested");
    append_line(&dir, MAX_BYTES, "hello").unwrap();
    let got = std::fs::read_to_string(dir.join(LOG_FILE)).unwrap();
    assert!(got.contains("hello"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
}

/// 时间戳要带日期、毫秒与偏移:用户说"早上九点多"时要能对上。
#[test]
fn stamp_has_date_and_offset() {
    let s = stamp();
    assert_eq!(s.len() > 20, true, "{s}");
    assert!(s.contains('-') && s.contains(':'), "{s}");
    // 形如 2026-10-20 12:45:30.123+08:00
    assert!(s.contains('.') && (s.contains('+') || s.contains('-')), "{s}");
}

/// 测试构建里**默认不落盘**;显式 set_dir 之后才写 —— 两件事必须在同一条用例里验,
/// 因为"是否静音"是进程级全局状态,拆成两条会互相污染(并行跑时谁先谁后不定)。
///
/// 来由:第一次真机验证时,用户的 `diag.log` 里混进了一串
/// `C:\...\Temp\ts-wb-expired-*\...` 的测试行 —— 真出问题时要在一堆噪声里找线索。
#[test]
fn logging_is_muted_in_tests_until_a_dir_is_set() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_test_state();
    assert!(muted_for_tests(), "测试构建默认必须静音");

    let dir = tmpdir("armed");
    set_dir(dir.clone());
    assert!(!muted_for_tests(), "显式指定目录后必须能写");

    write("测试", "显式目录这一条应当落盘");
    let text = std::fs::read_to_string(dir.join(LOG_FILE)).unwrap_or_default();
    assert!(text.contains("显式目录这一条应当落盘"), "没落盘:{text:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 一行事件的**格式要稳定** —— 用户和 support 都按这个格式去读、去 grep。
/// 格式:`时间 会话 级别 范围 渠道 阶段 [code=…] [msg=…] 键=值…`
#[test]
fn the_event_line_format_is_stable() {
    let ev = Event::new("fetch", "http")
        .level(Level::Wire)
        .channel("4sapi")
        .code("E_HTTP_401")
        .fields(&[
            ("url", "https://api.example.com/v1/usage"),
            ("status", "401"),
            ("ms", "142"),
        ]);
    let s = format_event(&ev, "abcd1234");
    assert!(s.contains(" abcd1234 "), "要带会话 id:{s}");
    assert!(s.contains(" L2 "), "要带级别:{s}");
    assert!(s.contains(" fetch 4sapi http"), "要带范围/渠道/阶段:{s}");
    assert!(s.contains("code=E_HTTP_401"), "要带错误码:{s}");
    assert!(s.contains("url=https://api.example.com/v1/usage"), "{s}");
    assert!(s.contains("status=401"), "{s}");
    assert!(s.contains("ms=142"), "{s}");
}

/// 结构化字段的键名走白名单:不在白名单里的**直接丢弃**。
/// 这是"凡是叫 key/token/secret 的都不许进"的执行点。
#[test]
fn struct_fields_use_a_whitelist() {        assert!(allowed_key("url"));
    assert!(allowed_key("status"));
    assert!(!allowed_key("key"));
    assert!(!allowed_key("token"));
    assert!(!allowed_key("secret"));
    assert!(!allowed_key("password"));
    assert!(!allowed_key("cookie"));
    assert!(!allowed_key("authorization"));

    let ev = Event::new("fetch", "http").fields(&[
        ("url", "https://x.example/v1"),
        ("secret", "should-never-appear"),
    ]);
    let s = format_event(&ev, "abcd1234");
    assert!(s.contains("url=https://x.example/v1"), "{s}");
    assert!(!s.contains("should-never-appear"), "白名单外的键没被丢弃:{s}");
}

/// 落盘判据:成功的事件只进内存缓冲、不落盘;失败的事件落盘。
/// 这是"日志量"和"信息量"不矛盾的关键。
///
/// 这里只测**纯判据**(`Level::lands`)—— 落盘本身涉及全局目录,
/// 放进别的线程的用例会互相干扰(见 [`TEST_ARMED`] 的注释)。
#[test]
fn success_events_stay_in_memory_and_failures_land_on_disk() {
    // L0 / L1:总是落盘(它们很稀疏,而且信息密度最高)
    assert!(Level::Env.lands(false, false));
    assert!(Level::Decision.lands(false, false));
    // L2 成功 + 没开详细日志 → 不落盘
    assert!(!Level::Wire.lands(false, false));
    // L2 成功 + 开了详细日志 → 落盘("余额数字不对"这类问题要看成功响应)
    assert!(Level::Wire.lands(false, true));
    // L2 失败 → 永远落盘(不看详细日志开关)
    assert!(Level::Wire.lands(true, false));
    assert!(Level::Wire.lands(true, true));
    // L3 结果层:默认不落盘,详细日志下才落
    assert!(!Level::Result.lands(false, false));
    assert!(Level::Result.lands(false, true));
}

/// 上下文块**要节流**:每次失败都重写 20 行(其中 19 行上一轮已经写过),
/// 一个坏掉的渠道每分钟一轮,一天就能写 3 万行,把保留期从两周压到十几小时。
#[test]
fn context_block_is_throttled_like_other_repeats() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_test_state();
    let t0 = 1_800_000_000i64;
    // 第一次要带上下文
    assert!(context_due_at("fetch", t0));
    // 5 分钟内同样的失败不再带
    assert!(!context_due_at("fetch", t0 + 60));
    assert!(!context_due_at("fetch", t0 + 299));
    // 窗口过了,重新带一次
    assert!(context_due_at("fetch", t0 + REPEAT_WINDOW_SEC + 1));
    // 另一个范围互不影响
    assert!(context_due_at("checkin", t0 + 10));
}

/// 失败落盘时要带上上文(失败前的成功事件)—— 那才是"现场"。
#[test]
fn failure_lands_with_surrounding_context() {
    let _lock = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_test_state();
    // 直接摆一份"现场"进环形缓冲:别的用例也在往里塞东西,
    // 靠真实事件流来构造上下文是不稳的。
    set_ring((0..30).map(|i| format!("line-{i}")).collect());
    push_ring("the-failure", true);
    let (before, _after) = ring_context();
    assert_eq!(before.len(), CONTEXT_BEFORE, "上文要取满 {CONTEXT_BEFORE} 条");
    assert!(
        before.last().map(|s| s.contains("line-29")).unwrap_or(false),
        "上文要紧挨着失败那行:{before:?}"
    );
    // 失败之后的下一条 —— 它就是"下文"。**下一条到来时**才知道,
    // 所以失败那一刻不可能有下文(那时后面还没发生)。
    let prev_failed = push_ring("after-1", false);
    assert!(prev_failed, "上一条是失败时,这一条就是它的下文");
    let (before2, _after2) = ring_context();
    assert!(
        before2.last().map(|s| s.contains("the-failure")).unwrap_or(false),
        "上文要含失败那行:{before2:?}"
    );
}
