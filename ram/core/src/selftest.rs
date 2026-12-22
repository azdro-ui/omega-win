// --selftest: the C# engine's checks, one for one, plus the port's own (kernel struct offsets, C# journal compatibility).
// It only looks at the system (dry run); the few live checks act on this process or on a ping it starts itself.
use crate::engine::*;
use crate::ffi::*;
use crate::perito::{self, ProcSample, SysSample};
use crate::procs::{self, has, NEVER_TRIM, TRIMMABLE};
use crate::util::*;
use std::collections::HashMap;

pub fn run() -> i32 {
    let mut fail = 0;
    let mut ok = |c: bool, msg: &str| { println!("{} {}", if c { "ok   " } else { "FALHA" }, msg); if !c { fail += 1; } };
    let me = unsafe { GetCurrentProcessId() };
    let mut e = Engine::new(); e.dry_run = true; e.sample(); std::thread::sleep(std::time::Duration::from_millis(1100)); let s = e.sample();
    ok(e.policy_runs == 0, "autoteste só observa: nenhuma política agiu no sistema");
    ok(s.store_logical >= s.store_bytes && s.store_bytes >= s.store_resident && s.store_resident >= 0.0 && (s.store_logical == 0.0 || s.store_logical / s.store_bytes.max(1.0) > 1.0),
        &format!("depósito comprimido real: {} MB lógicos em {} MB ({} MB na RAM, o resto no pagefile)", n(mb(s.store_logical), 0), n(mb(s.store_bytes), 0), n(mb(s.store_resident), 0)));
    ok(s.avail > 0.0 && s.avail < s.total, &format!("PDH: disponível {} GB de {}", n(s.avail / 1e9, 1), n(s.total / 1e9, 1)));
    ok(s.commit_limit > s.total, &format!("commit {} / limite {} GB", n(s.committed / 1e9, 1), n(s.commit_limit / 1e9, 1)));
    ok(!s.compressed.is_nan(), &format!("depósito comprimido lido: {} MB", n(s.compressed / 1e6, 0)));
    ok(s.groups.len() > 10, &format!("processos agrupados: {} (sem abrir nenhum)", s.groups.len()));

    // the port's own: kernel snapshot offsets checked against what Windows reports for this very process
    let snap = procs::snapshot(); let mine = snap.iter().find(|p| p.pid == me).cloned().unwrap_or_default();
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) };
    ok(eq_ic(&mine.name, "omega-ram") && (mine.private - pmc.private as i64).abs() < 8 << 20 && (mine.ws - pmc.ws as i64).abs() < 8 << 20 && mine.priv_ws > 1 << 20 && mine.priv_ws <= mine.ws
        && mine.faults > 0 && mine.threads >= 1 && procs::start_ticks(me) == net_ticks(mine.create) && procs::start_ticks(me) > 0,
        &format!("retrato do kernel bate com este processo ({} processos: nome, memória privada {} MB, conjunto {} MB, início, faltas, threads)", snap.len(), n(mb(mine.private as f64), 0), n(mb(mine.ws as f64), 0)));
    ok(procs::image_path(me).ends_with(r"\omega-ram.exe"), "caminho da imagem sem abrir o processo");
    ok(net_ticks(parse_s("2026-12-04T20:00:00")) > 0 && fmt_s(parse_s("2026-12-04T20:00:00")) == "2026-12-04T20:00:00" && n(1234567.891, 1) == "1,234,567.9" && p0(1.0) == "100 %",
        "datas e números no mesmo formato do C# (apps.txt, logs)");

    ok(procs::classify("vgc", r"c:\program files\riot vanguard\vgc.exe") == "sistema", "anti-cheat nunca é alvo");
    ok(has(NEVER_TRIM, "riot client") && has(NEVER_TRIM, "riotclientservices"), "P1/P2 nunca mexem no Riot Client (vizinho do Vanguard)");
    ok(crate::brain::why_not_contain("EOSOverlayRenderer-Win64-Shipping", "RocketLeague").is_some() && crate::brain::why_not_contain("nvcontainer", "RocketLeague").is_some(),
        "overlays do jogo (Epic, NVIDIA) nunca são contidos nem comprimidos: travavam a imagem ao voltar do alt-tab");
    use crate::p1::*;
    ok(!p2_should_restore(true, false, true, 10.0) && p2_should_restore(true, false, true, 61.0) && p2_should_restore(true, false, false, 1.0) && p2_should_restore(false, true, true, 0.0) && !p2_should_restore(true, true, true, 999.0),
        "P2: alt-tab de 10 s não restaura; 60 s fora, jogo fechado ou P2 desligada restauram");
    ok(procs::classify("MsMpEng", r"c:\programdata\microsoft\windows defender\platform\4.18\msmpeng.exe") == "sistema", "Defender nunca é alvo");
    ok(has(NEVER_TRIM, "discord") && has(NEVER_TRIM, "msedgewebview2") && has(NEVER_TRIM, "omega-dock") && !TRIMMABLE.contains(&procs::classify("claude", r"c:\x\claude.exe")), "P1 nunca comprime voz/música, widgets do Omega ou ferramentas de dev");
    ok(procs::classify("tlou-i", r"\device\harddiskvolume2\games\the last of us part i\tlou-i.exe") == "jogo", "jogo reconhecido");
    ok(procs::classify("opera", r"c:\users\x\appdata\local\programs\opera gx\opera.exe") == "navegador", "navegador reconhecido");
    let t0 = now(); let h: Vec<(Ft, f64)> = (0..10).map(|i| (add_secs(t0, 2.0 * i as f64), 6e9 - i as f64 * 1e8)).collect();
    ok((forecast(&h, 60.0) - (6e9 - 9e8 - 3e9)).abs() < 1e8, "previsão linear (perde 50 MB/s → -3 GB em 60 s)");
    ok((0..=100).contains(&s.pressure), &format!("índice de pressão: {}", s.pressure));
    ok(pressure_index(0.96e9, 15.93e9, 0.5, 5.0) >= 70 && pressure_index(5e9, 15.93e9, 0.5, 5.0) < 30, "pressão: 0,96 GB livres = alta; 5 GB livres = baixa");
    e.apps.insert("adobe premiere pro".into(), AppInfo { name: "Adobe Premiere Pro".into(), last_front: MIN, peak_private: 16_000_000_000 });
    let gs = vec![Group { name: "Adobe Premiere Pro".into(), kind: "pesado", ..Default::default() }, Group { name: "opera".into(), kind: "navegador", ..Default::default() }];
    let seen = |v: &[&str]| v.iter().map(|x| x.to_lowercase()).collect::<std::collections::HashSet<_>>();
    ok(predict_launch(&e, &gs, &seen(&["opera"]), 3e9).is_some(), "previsão: Premiere abrindo (pico 16 GB, 3 GB livres) dispara a P1");
    ok(predict_launch(&e, &gs, &seen(&["opera", "Adobe Premiere Pro"]), 3e9).is_none(), "previsão: app que já estava aberto não dispara de novo");
    e.apps.get_mut("adobe premiere pro").unwrap().peak_private = 1_000_000_000;
    ok(predict_launch(&e, &gs, &seen(&["opera"]), 3e9).is_none(), "previsão: app leve não dispara");
    use crate::guards::*;
    ok(pagefile_verdict(true, true, 25600, 3835, 79.0).is_none(), "pagefile: gerenciado, 79 GB livres = nada a fazer");
    ok(pagefile_verdict(false, false, 0, 0, 79.0).is_some(), "pagefile: desligado = aviso");
    ok(pagefile_verdict(true, true, 25600, 3835, 6.0).is_some(), "pagefile: sem espaço para crescer = aviso");
    ok(pagefile_verdict(true, false, 4096, 3900, 79.0).is_some(), "pagefile: fixo e quase cheio = aviso");
    let pfs = pagefiles(); ok(!pfs.is_empty() && pfs[0].0.to_lowercase().ends_with("pagefile.sys") && pfs[0].1 > 0, &format!("pagefile lido do kernel, sem WMI: {}", pfs.iter().map(|p| format!("{} {} MB", p.0, p.1)).collect::<Vec<_>>().join(", ")));
    crate::TOKEN.get_or_init(|| "t0k3n".into());
    ok(!crate::write_allowed("127.0.0.1:47820", "x") && !crate::write_allowed("evil.example:47820", "t0k3n") && crate::write_allowed("127.0.0.1:47820", "t0k3n"), "painel: só aceita alteração com token e Host local");
    let series = |f: &dyn Fn(i64) -> f64| (0..30).map(|i| f(i) as i64).collect::<Vec<i64>>();
    ok(leak_verdict(&series(&|i| 400e6 + i as f64 * 40e6)).is_some(), "vazamento: +40 MB a cada 5 min por 2,5 h é detectado");
    ok(leak_verdict(&series(&|i| 900e6 + (i % 6) as f64 * 120e6)).is_none(), "vazamento: serra de coleta de lixo sem crescimento líquido não conta");
    ok(leak_verdict(&series(&|i| if i < 15 { 1e9 } else { 2.2e9 })).is_none(), "vazamento: um salto único (abriu um arquivo) não conta");
    ok(leak_verdict(&series(&|i| 3e9 + i as f64 * 10e6)).is_none(), "vazamento: crescimento pequeno perto do tamanho do app não conta");
    ok(leak_verdict(&series(&|i| 400e6 + i as f64 * 40e6)[..20]).is_none(), "vazamento: menos de 2 h de dados não decide");
    let jf = std::env::temp_dir().join("omega-ram-selftest-lowered.txt");
    set_mem_priority(me, 2); let _ = std::fs::write(&jf, format!("{}|{}\r\n99999999|1\r\nlixo\r\n", me, procs::start_ticks(me)));
    let was_low = get_mem_priority(me) == 2; let rest = restore_leftovers(&jf);
    ok(was_low && rest == 1 && get_mem_priority(me) == 5 && !jf.exists(), "recuperação: processo rebaixado antes de uma parada volta ao normal (PID morto e linha inválida ignorados)");
    let _ = std::fs::write(&jf, format!("{}|12345\r\n", me)); set_mem_priority(me, 2); restore_leftovers(&jf);
    ok(get_mem_priority(me) == 2, "recuperação: PID reaproveitado por outro processo não é tocado"); set_mem_priority(me, 5);
    let mut td = HashMap::new(); let tt0 = parse_s("2026-01-01T00:00:00");
    let i0 = tab_idle_min(&mut td, 7, 100, 0.0, tt0); let mut i1 = 0.0; for m in 1..=12 { i1 = tab_idle_min(&mut td, 7, 100, m as f64 * 100.0, add_secs(tt0, 60.0 * m as f64)); }
    let i2 = tab_idle_min(&mut td, 7, 100, 1200.0 + 2000.0, add_secs(tt0, 13.0 * 60.0)); let i3 = tab_idle_min(&mut td, 7, 999, 0.0, add_secs(tt0, 14.0 * 60.0));
    ok(rebounded(2700 << 20, 2690 << 20, 3.0) && !rebounded(2700 << 20, 160 << 20, 3.0) && !rebounded(2700 << 20, 2690 << 20, 25.0), "abas: recarregou >50% em 10 min = não comprimir mais; ficou comprimida ou voltou depois = ok");
    ok(i0 == 0.0 && (i1 - 12.0).abs() < 0.01 && i2 == 0.0 && i3 == 0.0, "abas: 12 min com 100 ms/min = ociosa; 2 s de CPU = ativa de novo; PID reaproveitado recomeça");
    let js = e.state_json(&s, 0) + &hist_line(&s);
    ok(serde_json::from_str::<serde_json::Value>(&e.state_json(&s, 0)).is_ok() && serde_json::from_str::<serde_json::Value>(&hist_line(&s)).is_ok() && !js.contains("NaN"), "JSON do painel válido");

    // perito
    let mut d = perito::Detector::default(); let mut hits = vec![]; let mut t = 0.0;
    for i in 0..60 * 144 { let ft = if i % 723 == 722 && i / 723 != 4 { 60.0 } else { 7.0 + (i % 5) as f64 * 0.2 }; t += ft; if d.feed(ft) { hits.push(t / 1000.0); } }
    let per_ = perito::periodicity(&hits); let expected = (722.0 * 7.4 + 60.0) / 1000.0;
    ok(hits.len() >= 9 && (per_ - expected).abs() < 0.1, &format!("perito: {} travadas detectadas, período {} s (uma faltando não engana)", hits.len(), n(per_, 2)));
    ok(perito::periodicity(&[1.0, 2.7, 6.1, 6.9, 11.8, 13.0, 19.4]) == 0.0, "perito: travadas aleatórias não viram 'periódicas'");
    let sys_of = |f: &dyn Fn(f64) -> SysSample| (0..100).map(|i| f(i as f64 * 100.0)).collect::<Vec<_>>();
    let calm = sys_of(&|x| SysSample { t: x, page_reads: 20.0, disk_mb: 1.0, dpc: 0.5, isr: 0.3, ..Default::default() });
    let disk = sys_of(&|x| SysSample { t: x, page_reads: if (9300.0..=9500.0).contains(&x) { 2400.0 } else { 20.0 }, disk_mb: if x >= 9300.0 { 90.0 } else { 1.0 }, dpc: 0.5, isr: 0.3, ..Default::default() });
    let dpc = sys_of(&|x| SysSample { t: x, page_reads: 20.0, disk_mb: 1.0, dpc: if (9300.0..=9500.0).contains(&x) { 9.0 } else { 0.5 }, isr: 0.3, ..Default::default() });
    let ps = |x: f64, od: f64| ProcSample { t: x, cpu: HashMap::from([("OneDrive".to_string(), od), ("game".to_string(), 80.0)]), faults: HashMap::new() };
    let procs_: Vec<ProcSample> = (0..30).map(|i| ps(i as f64 * 333.0, 2.0)).collect();
    let busy: Vec<ProcSample> = (0..30).map(|i| { let x = i as f64 * 333.0; ps(x, if (9000.0..=9700.0).contains(&x) { 95.0 } else { 2.0 }) }).collect();
    ok(perito::attribute(9500.0, 60.0, 10.0, 10.0, "game", &disk, &procs_).0 == "disco", "perito: pico de leitura de disco no instante = disco");
    let with_disks = |hot: &str| disk.iter().map(|s| SysSample { disks: vec![("D:".into(), if hot == "D:" && s.t >= 9300.0 { 80.0 } else { 0.5 }), ("G: C:".into(), if hot == "C:" && s.t >= 9300.0 { 80.0 } else { 0.5 })], ..s.clone() }).collect::<Vec<_>>();
    let dr = perito::Drives { pagefile: vec!['C'], game: Some('D') };
    let pg = perito::attribute_disks(perito::attribute(9500.0, 60.0, 10.0, 10.0, "game", &with_disks("C:"), &procs_), 9500.0, 60.0, &with_disks("C:"), &dr);
    let gm = perito::attribute_disks(perito::attribute(9500.0, 60.0, 10.0, 10.0, "game", &with_disks("D:"), &procs_), 9500.0, 60.0, &with_disks("D:"), &dr);
    ok(pg.0 == "disco:G: C:" && pg.1.contains("pagefile") && gm.0 == "disco:D:" && gm.1.contains("o jogo lendo") && perito::kind_label(&gm.0) == "leitura de disco (D:)",
        &format!("perito: leitura de disco separada por disco físico ({} | {})", pg.1, gm.1));
    let drv = nt_drive(&procs::image_path(me)); ok(drv.is_some_and(|c| c.is_ascii_uppercase()), &format!("unidade de um caminho do kernel: {:?}", drv));
    ok(perito::attribute(9500.0, 60.0, 10.0, 10.0, "game", &dpc, &procs_).0 == "driver", "perito: pico de DPC no instante = driver");
    ok(perito::attribute(9500.0, 60.0, 10.0, 10.0, "game", &calm, &busy).0 == "proc:OneDrive", "perito: OneDrive a 95% no instante = OneDrive (o próprio jogo nunca é culpado externo)");
    ok(perito::attribute(9500.0, 60.0, 55.0, 10.0, "game", &calm, &procs_).0 == "jogo-cpu", "perito: sem culpado de fora e CPU do quadro ocupada = o próprio jogo (CPU)");
    ok(perito::attribute(9500.0, 60.0, 10.0, 10.0, "game", &[], &[]).0 == "espera", "perito: sem dados nem quadro ocupado = sincronização");
    // benchmark: 9,900 frames at 4 ms + 90 at 10 ms + 10 at 50 ms -> avg ~243 FPS, 1% low 100 (10 ms), 0.1% low 20 (50 ms)
    let mut fts: Vec<f32> = vec![4.0; 9900]; fts.extend(vec![10.0; 90]); fts.extend(vec![50.0; 10]);
    let st = perito::fps_stats(&fts).unwrap_or_default();
    ok((st.0 - 1000.0 / 4.106).abs() < 1.0 && (st.1 - 100.0).abs() < 0.01 && (st.2 - 20.0).abs() < 0.01 && perito::fps_stats(&fts[..500]).is_none(),
        &format!("benchmark: {} FPS médio, 1% low {}, 0.1% low {} (menos de 1000 quadros não conta)", n(st.0, 0), n(st.1, 0), n(st.2, 0)));
    // a recorded capture as PresentMon writes it: UTF-8 BOM, v2 columns, 2000 frames of 7 ms with a 60 ms hitch every 400
    let mut csv = String::from("\u{feff}Application,ProcessID,CPUStartTime,FrameTime,CPUBusy,GPUBusy\r\n"); let mut cs_ = 0.0;
    for i in 0..2000 { let ft = if i % 400 == 399 { 60.0 } else { 7.0 }; csv += &format!("game.exe,1,{:.4},{:.4},{:.4},1.0\r\n", cs_, ft, ft * 0.9); cs_ += ft; }
    let (fr, st_n) = perito::analyse_text("game", &csv);
    ok(fr == 2000 && st_n == 5,&format!("perito: gravação com BOM lida ({} quadros, {} travadas de 60 ms; o C# descartava o BOM sozinho)", fr, st_n));
    // in front from 1 s to 60 s, away until 80 s, back until 100 s (looked at 10x/s)
    let mut fo = perito::Focus::default(); for i in 0..=1000 { let t = i as f64 * 100.0; fo.see(t, (1000.0..60000.0).contains(&t) || t >= 80000.0); }
    ok(fo.steady(5000.0, 5060.0) && fo.steady(90000.0, 90060.0) && !fo.steady(2000.0, 2060.0) && !fo.steady(59800.0, 60300.0) && !fo.steady(70000.0, 70033.0) && !fo.steady(81000.0, 81060.0) && (fo.front_ms - 75000.0).abs() < 300.0,
        &format!("perito: fora do jogo, saindo e voltando não contam ({} s na frente de 100)", n(fo.front_ms / 1000.0, 1)));
    ok(perito::is_game(r"\Device\HarddiskVolume3\x\Game.exe", "game") && !perito::is_game(r"\Device\x\game-launcher.exe", "game") && !perito::is_game("", "game"), "perito: o jogo na frente é reconhecido pelo nome do processo");
    let tot = perito::proc_totals(); ok(tot.len() > 30 && tot.contains_key("explorer"), &format!("perito: retrato de CPU por processo sem abrir processos ({} apps)", tot.len()));

    // brain
    use crate::brain::*;
    let mut m = GameMind::default();
    let bp = |v: &[(&str, i32)]| v.iter().map(|(k, c)| (k.to_string(), *c)).collect::<HashMap<_, _>>();
    let n1 = learn(&mut m, "tlou-i", &bp(&[("OneDrive", 6), ("Discord", 4), ("System", 9), ("tlou-i", 7)]), 2, 30, 60.0, &[]);
    ok(m.contain == vec!["OneDrive".to_string()] && n1.iter().any(|x| x.starts_with("Discord") && x.contains("voz/música")) && n1.iter().any(|x| x.starts_with("System") && x.contains("sistema")),
        "cérebro: OneDrive (6 travadas) contido; Discord e System só relatados; o jogo nunca");
    learn(&mut m, "tlou-i", &bp(&[("OneDrive", 1)]), 0, 4, 60.0, &["OneDrive".into()]);
    let n3 = learn(&mut m, "tlou-i", &HashMap::new(), 0, 3, 60.0, &["OneDrive".into()]);
    ok(m.contain.contains(&"OneDrive".to_string()) && n3.iter().any(|x| x.contains("funcionou")), "cérebro: 6 → 0,5 travadas/h contido = funcionou, continua");
    let mut m2 = GameMind::default();
    learn(&mut m2, "g", &bp(&[("Steam", 5)]), 0, 9, 60.0, &[]);
    learn(&mut m2, "g", &bp(&[("Steam", 5)]), 0, 9, 60.0, &["Steam".into()]);
    let n4 = learn(&mut m2, "g", &bp(&[("Steam", 4)]), 0, 9, 60.0, &["Steam".into()]);
    learn(&mut m2, "g", &bp(&[("Steam", 6)]), 0, 9, 60.0, &[]);
    ok(!m2.contain.contains(&"Steam".to_string()) && m2.gave_up.contains(&"Steam".to_string()) && n4.iter().any(|x| x.contains("desfeito")), "cérebro: conter não ajudou (5 → 4,5/h) = desfeito e não tenta de novo");
    learn(&mut m2, "g", &HashMap::new(), 7, 10, 30.0, &[]);
    ok(m2.memory_sensitive, "cérebro: 7 de 10 travadas por disco = jogo sensível a paginação");
    let back: HashMap<String, GameMind> = serde_json::from_str(&serde_json::to_string(&HashMap::from([("g".to_string(), m2.clone())])).unwrap()).unwrap();
    let csharp: Result<HashMap<String, GameMind>, _> = serde_json::from_str(r#"{"RocketLeague":{"Sessions":4,"MemorySensitive":true,"Contain":["nvcontainer"],"GaveUp":[],"Before":{"nvcontainer":12.5},"Trials":{"nvcontainer":[3.1]},"Log":["03/12 19:46 x"]}}"#);
    ok(back["g"].memory_sensitive && back["g"].gave_up.contains(&"Steam".to_string()) && back["g"].sessions == m2.sessions && csharp.is_ok_and(|c| c["RocketLeague"].memory_sensitive && c["RocketLeague"].contain[0] == "nvcontainer"),
        "cérebro: memória salva e lida de volta (inclusive o brain.json que o C# gravou)");
    let cf = std::env::temp_dir().join("omega-contained-selftest.txt");
    let before = unsafe { GetPriorityClass(GetCurrentProcess()) }; unsafe { SetPriorityClass(GetCurrentProcess(), 0x4000) }; eco_qos(unsafe { GetCurrentProcess() }, true);
    let _ = std::fs::write(&cf, format!("{}|{}|{}\r\n99999999|1|32\r\nlixo\r\n", me, procs::start_ticks(me), before));
    let rel = release_contained(&cf); let after = unsafe { GetPriorityClass(GetCurrentProcess()) };
    ok(rel == 1 && after == before && !cf.exists(), "cérebro: contenção desfeita pelo journal (PID morto e linha inválida ignorados)");

    // P4 on ourselves: 96 MB touched -> snapshot -> trimmed -> read back -> resident again
    use crate::rehydrate::*;
    let mut block = vec![0u8; 96 << 20]; for i in (0..block.len()).step_by(4096) { block[i] = 1; }
    let ws_now = || { let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() }; unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) }; c.ws as i64 };
    let hh = Proc::open(me, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_SET_QUOTA).unwrap();
    let (r, bytes) = ws_ranges(hh.0); let snap_ok = bytes >= 96 << 20 && !r.is_empty();
    unsafe { K32EmptyWorkingSet(hh.0) }; std::thread::sleep(std::time::Duration::from_millis(500)); let trimmed = ws_now();
    let sn = Snap { pid: me, ticks: procs::start_ticks(me), name: "self".into(), ranges: r.clone(), bytes, at: now() };
    let back_b = rehydrate_one(&sn, &mut vec![0u8; 1 << 20]); let after_ws = ws_now();
    ok(snap_ok && back_b >= bytes && after_ws - trimmed >= 80 << 20, &format!("P4: retrato de {} MB residentes ({} faixas), comprimido para {} MB, reidratado para {} MB", n((bytes >> 20) as f64, 0), r.len(), n((trimmed >> 20) as f64, 0), n((after_ws >> 20) as f64, 0)));
    ok(rehydrate_one(&Snap { ticks: 12345, ..sn.clone() }, &mut vec![0u8; 4096]) == 0, "P4: PID reaproveitado por outro processo não é tocado");
    std::hint::black_box(&block);
    let va = unsafe { VirtualAlloc(std::ptr::null_mut(), 512 << 20, 0x3000, 0x04) } as u64; let (b0, b1) = (va, va + (512 << 20));
    for off in (0..128u64 << 20).step_by(4096) { unsafe { *((b0 + off) as *mut u8) = 1 }; }
    let (r2, _) = ws_ranges(hh.0); let in_block: u64 = r2.iter().map(|x| (x.0 + x.1).min(b1).saturating_sub(x.0.max(b0))).sum();
    unsafe { VirtualFree(va as _, 0, 0x8000) };
    ok((120 << 20..=136 << 20).contains(&in_block), &format!("P4: de 512 MB reservados e 128 MB usados, o retrato cobre {} MB (sem inflar a RAM)", n((in_block >> 20) as f64, 0)));

    // P5
    use crate::console::*;
    ok(should_freeze("opera", false, false) && should_freeze("claude", false, false) && should_freeze("OneDrive", false, false), "P5: congela Opera, Claude e OneDrive");
    ok(!should_freeze("AcrobatNotificationClient", false, false), "P5: app da Store que o Windows já suspende sozinho fica de fora");
    ok(!should_freeze("Discord", false, false) && !should_freeze("Spotify", false, false) && !should_freeze("vgc", false, false) && !should_freeze("explorer", false, false) && !should_freeze("msedgewebview2", false, false),
        "P5: nunca congela voz/música, anti-cheat, Explorer ou widgets");
    ok(should_freeze("EpicGamesLauncher", false, false) && !should_freeze("EpicGamesLauncher", true, false) && !should_freeze("opera", false, true), "P5: launcher da Epic só congela se o jogo não for da Epic; app em foco nunca");
    let dirs = vec![r"\games\rocketleague\".to_string(), r"\games\deadbydaylight\".to_string()];
    ok(is_epic_game(r"\device\harddiskvolume5\games\rocketleague\binaries\win64\rocketleague.exe", &dirs) && is_epic_game(r"\device\harddiskvolume2\program files\epic games\fortnite\x.exe", &[])
        && !is_epic_game(r"\device\harddiskvolume5\games\riot games\valorant\live\valorant.exe", &dirs), "P5: Rocket League em D:\\Games\\rocketleague é jogo da Epic (pelos manifestos); Valorant não");
    let real = epic_install_dirs();
    ok(real.iter().all(|d| d.starts_with('\\') && d.ends_with('\\')), &format!("P5: manifestos da Epic lidos: {}", if real.is_empty() { "nenhum".into() } else { real.join(" ") }));
    ok(!regrew(300 << 20, 260 << 20) && regrew(400 << 20, 260 << 20), "P5: após alt-tab só recomprime quem cresceu mais de 64 MB");
    let jf = std::env::temp_dir().join("omega-ram-selftest-frozen.txt"); let _ = std::fs::remove_file(&jf);
    use std::os::windows::process::CommandExt;
    if let Ok(mut victim) = std::process::Command::new("ping.exe").args(["-n", "120", "127.0.0.1"]).creation_flags(0x08000000).stdout(std::process::Stdio::null()).spawn() {
        std::thread::sleep(std::time::Duration::from_millis(300)); let vid = victim.id();
        let froze = freeze_one(vid, true, &jf);
        let sus = procs::snapshot().iter().any(|p| p.pid == vid && procs::all_suspended(p));
        append(&jf, &format!("{}|12345\r\nlixo\r\n", vid));   // reused PID + junk: ignored
        let back_n = thaw_journal(&jf); let still = procs::snapshot().iter().any(|p| p.pid == vid && procs::all_suspended(p));
        ok(froze && sus && back_n == 1 && !still && !jf.exists(), "P5: congela, anota no diário e o diário descongela (PID reaproveitado e linha inválida ignorados)");
        let _ = victim.kill();
    } else { ok(false, "P5: ping de teste não iniciou"); }
    let cs = std::fs::read_to_string(crate::console::frozen_file()).unwrap_or_default();
    ok(cs.lines().all(|l| l.split('|').count() == 2), "P5: diário no mesmo formato do C# (PID|início), os dois motores se entendem");

    // effect line + P6
    use crate::store::*;
    let nt = Note { label: "P5".into(), at: tt0, avail: 3e9, logical: 1e9, bytes: 0.4e9, resident: 0.4e9 };
    let s2 = S { at: add_secs(tt0, 31.0), avail: 5.9e9, store_logical: 4e9, store_bytes: 1.5e9, store_resident: 0.5e9, ..Default::default() };
    let line = effect_line(&nt, &s2);
    ok(line.contains("31 s") && line.contains("+2.70 GB") && line.contains("+2.79 GB lógicos") && line.contains("ocupando +1.02 GB") && line.contains("+0.93 GB no pagefile"),
        &format!("efeito real: disponível, depósito lógico/físico e quanto foi para o pagefile ({})", line));
    use crate::senpai::*;
    ok(p6_need(7e9, 16e9) == 0.0 && (p6_need(4e9, 16e9) - 1.6e9).abs() < 1e6, "P6: só age com menos de 35% de RAM disponível (4 GB de 16 = falta 1,6 GB)");
    ok(p6_cooldown(-1.0) == 10.0 && p6_cooldown(0.1) < 20.0 && p6_cooldown(0.5) == 50.0 && p6_cooldown(0.8).is_infinite(), "P6: quem volta pouco é recomprimido em 10–20 min; 50% = 50 min; > 70% = deixado em paz");
    ok(p6_pace(1.0, 120.0) == 0.5 && p6_pace(0.25, 300.0) == 0.25 && (p6_pace(0.5, 10.0) - 0.6).abs() < 1e-9, "P6: volta acima de 50 MB/min reduz o ritmo pela metade (mínimo 25%); calma devolve aos poucos");
    ok((ema(-1.0, 0.3) - 0.3).abs() < 1e-9 && (ema(0.3, 0.8) - 0.5).abs() < 1e-9, "P6: média móvel do rebote por app");

    // hardware advisor: an SMBIOS table with this PC's case (4 slots, one 16 GB module rated 3600 running at 3200), then the real one
    use crate::hw;
    let mut sm: Vec<u8> = vec![16, 0x17, 0, 0, 3, 3, 3, 0, 0, 0, 0, 0xFE, 0xFF, 4, 0]; sm.resize(0x17, 0); sm.extend([0, 0]);
    let mut t17 = vec![0u8; 0x28]; t17[0] = 17; t17[1] = 0x28; t17[0x0C..0x0E].copy_from_slice(&16384u16.to_le_bytes()); t17[0x10] = 1; t17[0x11] = 2;
    // SMBIOS carries the JEDEC base speed: 3200 on this module (the 3600 XMP profile is only in the part number)
    t17[0x15..0x17].copy_from_slice(&3200u16.to_le_bytes()); t17[0x17] = 3; t17[0x1A] = 4; t17[0x20..0x22].copy_from_slice(&3200u16.to_le_bytes());
    sm.extend(t17); sm.extend(b"DIMM 1\0P0 CHANNEL A\0Kingston\0KF3600C18D4/16GX\0\0"); sm.extend([127, 4, 0, 0, 0, 0]);
    let (slots, dimms) = hw::parse_smbios(&sm);
    let fake_cpu = hw::Cpu { name: "x".into(), cores: 8, threads: 16, l3: 1 };
    let adv = hw::advice(&fake_cpu, slots, &dimms, &None, &[], &[], 0);
    ok(slots == 4 && dimms.len() == 1 && dimms[0].mb == 16384 && dimms[0].rated == 3200 && hw::part_speed("KF3600C18D4/16GX") == 3600 && hw::part_speed("F4-3600C16D-16GVKC") == 3600 && hw::part_speed("CMK16GX4M2B3200C16") == 3200 && hw::part_speed("M378A1K43CB2-CTD") == 0 && dimms[0].configured == 3200 && dimms[0].part == "KF3600C18D4/16GX" && hw::channels(&dimms) == 1
        && adv.iter().any(|a| a.contains("canal único") && a.contains("KF3600C18D4/16GX")) && adv.iter().any(|a| a.contains("XMP")),
        "hardware: SMBIOS lido (4 slots, 1 módulo 16 GB; 3600 lido do código do módulo, roda a 3200) → recomenda segundo módulo igual e ligar o XMP");
    let (rs, rd) = hw::ram(); let c = hw::cpu(); let dk = hw::disks();
    ok(rs >= 1 && !rd.is_empty() && c.threads > 0 && !c.name.is_empty() && dk.iter().any(|d| d.letters.contains(&'C')) && dk.iter().all(|d| d.bus != "?"),
        &format!("hardware real: {} · {} módulo(s) em {} slots · {} disco(s) físico(s)", c.name, rd.len(), rs, dk.len()));

    // P7 (off by default): the rules, then a real cap on this process, released through the journal like after a crash
    use crate::p7;
    ok(p7::first_cap(1000 << 20) == 300 << 20 && p7::first_cap(100 << 20) == 64 << 20, "P7: teto de 30% da memória privada, nunca abaixo de 64 MB");
    ok(p7::adjust(300, 1000, 10.0) == Some(300) && p7::adjust(300, 1000, 80.0) == Some(450) && p7::adjust(700, 1000, 80.0).is_none(),
        "P7: voltando > 50 MB/min o teto cresce 1,5x; se chegaria ao tamanho antigo, solta");
    ok(!policy_on("p7") || std::fs::read_to_string(hf("policies.txt")).unwrap_or_default().contains("p7=on"), "P7: desligada a menos que você ligue (--policy p7 on)");
    let mut big = vec![0u8; 256 << 20]; for i in (0..big.len()).step_by(4096) { big[i] = 1; }
    let w0 = ws_now(); let capped_ok = p7::set_cap(me, 64 << 20); std::thread::sleep(std::time::Duration::from_millis(400));
    let (w1, hard) = (ws_now(), p7::has_hard_cap(me));
    let cj = std::env::temp_dir().join("omega-ram-selftest-capped.txt");
    let _ = std::fs::write(&cj, format!("{}|{}|{}\r\n{}|12345|1\r\nlixo\r\n", me, procs::start_ticks(me), 64 << 20, me));
    let rel = p7::recover(&cj); let freed_cap = !p7::has_hard_cap(me);
    for i in (0..big.len()).step_by(4096) { big[i] = 2; } let w2 = ws_now(); std::hint::black_box(&big);
    ok(capped_ok && hard && w0 > 250 << 20 && w1 <= 100 << 20 && rel == 1 && freed_cap && !cj.exists() && w2 > 250 << 20,
        &format!("P7: teto real neste processo ({} → {} MB), solto pelo diário como após uma queda (PID reaproveitado ignorado), memória volta ({} MB)", w0 >> 20, w1 >> 20, w2 >> 20));
    drop(big);

    // P8: who is slowed, then a real change on this process undone through the journal like after a crash
    use crate::p8;
    let ap = r"\device\harddiskvolume3\program files\x\x.exe";
    ok(p8::slows("opera", "navegador", ap) && p8::slows("EpicWebHelper", "app", ap) && !p8::slows("Discord", "comunicacao", ap) && !p8::slows("obs64", "app", ap) && !p8::slows("vgc", "sistema", ap)
        && !p8::slows("GameInputRedistService", "app", ap) && !p8::slows("TextInputHost", "app", r"\device\harddiskvolume3\windows\systemapps\x\textinputhost.exe") && !p8::slows("omega-dock", "app", ap) && !p8::slows("jogo", "jogo", ap),
        "P8: segura o disco dos apps de fundo, nunca do jogo, de gravadores, do anti-cheat, dos controles, do Windows ou do Omega");
    let ij = std::env::temp_dir().join("omega-ram-selftest-io.txt"); let _ = std::fs::write(&ij, format!("{}|12345|0\r\nlixo\r\n", me));
    let (low, during, again) = (p8::lower(me, &ij), p8::get(me), p8::lower(me, &ij)); let back = p8::recover(&ij);
    ok(low && during == Some(1) && !again && back == 1 && p8::get(me) == Some(2) && !ij.exists(), "P8: disco em segundo plano de verdade neste processo e devolvido pelo diário (PID reaproveitado ignorado)");

    println!("{}", if fail == 0 { "selftest ok".to_string() } else { format!("{} falha(s)", fail) });
    if fail == 0 { 0 } else { 1 }
}
