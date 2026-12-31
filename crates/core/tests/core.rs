use safer_core::{agents, apps, auto, clean, cloud, dupes, engine::Engine, git, grow, guard::{Guard, How, Shield}, history::*, junk::*, kind, now, scan, tree::*};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;

fn file(p: impl AsRef<Path>, bytes: usize) {
    fs::create_dir_all(p.as_ref().parent().unwrap()).unwrap();
    fs::write(p, vec![7u8; bytes]).unwrap();
}
fn sh(dir: &Path, cmd: &str) {
    let o = Command::new("/bin/sh").arg("-c").arg(cmd).current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    assert!(o.status.success(), "{cmd}: {}", String::from_utf8_lossy(&o.stderr));
}
fn tmp() -> (tempfile::TempDir, String) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().canonicalize().unwrap().to_string_lossy().into_owned();
    (d, p)
}
fn full(root: &str) -> Tree {
    scan::scan(root, &HashSet::new(), 4, &Default::default())
}
/// Состарить всё дерево на столько дней.
fn age(dir: &str, days: u32) {
    sh(Path::new(dir), &format!("find . -exec touch -h -t $(date -v-{days}d +%Y%m%d%H%M) {{}} +"));
}
/// Проверка без условия о недавних правках: в тестах всё создано только что.
fn calm(h: &str) -> Guard {
    let mut g = Guard::new(h, Shield::default());
    g.recent = 0;
    g
}
const M: usize = 1 << 20;

fn flat(t: &Tree) -> Vec<(String, u64, u32, u16)> {
    let mut v = vec![];
    let mut s = vec![0];
    while let Some(i) = s.pop() {
        let n = &t.nodes[i as usize];
        v.push((t.path(i), n.size, n.files, n.flags));
        s.extend(t.children(i));
    }
    v.sort();
    v
}

#[test]
fn sizes_match_du_with_hardlinks() {
    let (_d, r) = tmp();
    file(format!("{r}/a/big.bin"), 3 * M);
    file(format!("{r}/a/b/small.txt"), 5000);
    file(format!("{r}/имя с пробелом/ф.txt"), 9000);
    for i in 0..3000 {
        file(format!("{r}/many/f{i}"), 10);
    }
    fs::hard_link(format!("{r}/a/big.bin"), format!("{r}/a/b/link.bin")).unwrap();
    std::os::unix::fs::symlink("/", format!("{r}/loop")).unwrap();
    let t = full(&r);
    let out = Command::new("/usr/bin/du").args(["-sk", &r]).output().unwrap();
    let du: u64 = String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap().parse().unwrap();
    assert_eq!(t.nodes[0].size / 1024, du);
    assert_eq!(t.nodes[0].files, 3005);
    assert!(t.find(&format!("{r}/имя с пробелом")).is_some());
}

#[test]
fn clones_count_once() {
    let (_d, r) = tmp();
    file(format!("{r}/a.bin"), 4 * M);
    sh(Path::new(&r), "cp -c a.bin b.bin && mkdir d && cp -c a.bin d/c.bin");
    let t = full(&r);
    assert_eq!(t.nodes[0].size, 4 * M as u64);
}

#[test]
fn new_clones_add_nothing_between_scans() {
    let (_d, r) = tmp();
    let (_s, snap) = tmp();
    file(format!("{r}/app/a.bin"), 4 * M);
    file(format!("{r}/app/b.bin"), 3 * M);
    let e = Engine::new(&r, HashSet::new(), format!("{snap}/s").into());
    e.full_scan();
    let size = || e.tree.read().nodes[0].size;
    sh(Path::new(&r), "mkdir -p tmp && cp -cR app tmp/c1 && cp -cR app tmp/c2 && cp -cR app tmp/c3");
    e.refresh([(r.clone(), false)].into());
    assert_eq!(size(), 7 * M as u64, "новая папка с клонами");
    // Глубокое перечитывание папки, где данные числятся, не должно их потерять.
    e.refresh([(r.clone(), true)].into());
    assert_eq!(size(), 7 * M as u64);
    e.refresh([(format!("{r}/tmp"), true)].into());
    assert_eq!(size(), 7 * M as u64);
}

#[test]
fn emptying_trash_spares_what_came_later() {
    use safer_core::clean::{empty_trash, trash_entries};
    let (_d, h) = tmp();
    assert!(trash_entries(&h).is_err(), "Корзины нет или она закрыта");
    file(format!("{h}/.Trash/old/x.bin"), 10);
    file(format!("{h}/.Trash/same.txt"), 10);
    file(format!("{h}/keep.txt"), 10);
    let seen = trash_entries(&h).unwrap();
    assert_eq!(seen.len(), 2);
    file(format!("{h}/.Trash/later.txt"), 10);
    // Другой файл под тем же именем человек не видел.
    file(format!("{h}/new.txt"), 10);
    fs::rename(format!("{h}/new.txt"), format!("{h}/.Trash/same.txt")).unwrap();
    assert_eq!(empty_trash(&h, &seen).unwrap(), 0);
    let mut left: Vec<_> = trash_entries(&h).unwrap().into_iter().map(|e| e.0).collect();
    left.sort();
    assert_eq!(left, ["later.txt", "same.txt"]);
    assert!(Path::new(&format!("{h}/keep.txt")).exists());
}

#[test]
fn browser_copies_belong_to_the_browser() {
    let (_d, r) = tmp();
    file(format!("{r}/z/Chrome.app/x.bin"), 4 * M);
    sh(Path::new(&r), "mkdir -p a/c.code_sign_clone/1 && cp -c z/Chrome.app/x.bin a/c.code_sign_clone/1/x.bin");
    let t = full(&r);
    let size = |p: &str| t.nodes[t.find(&format!("{r}/{p}")).unwrap() as usize].size;
    assert_eq!((size("a"), size("z")), (0, 4 * M as u64));
}

#[test]
fn slice_names_the_places() {
    let (_d, h) = tmp();
    file(format!("{h}/Movies/a.mov"), 9 * M);
    file(format!("{h}/Movies/b.mov"), 6 * M);
    file(format!("{h}/dev/web/package.json"), 10);
    file(format!("{h}/dev/web/node_modules/x.mov"), 8 * M); // это зависимости, а не видео
    file(format!("{h}/mixed/clip.mp4"), 3 * M);
    file(format!("{h}/mixed/base.db"), 9 * M);
    let t = full(&h);
    let run = |k: &[&str]| {
        let k: Vec<String> = k.iter().map(|x| x.to_string()).collect();
        let (v, total) = safer_core::slice::pieces(&t, &h, &k, 40, false);
        let v: Vec<_> = v.into_iter().map(|p| (p.path[h.len()..].to_string(), p.size / M as u64)).collect();
        (v, total / M as u64)
    };
    assert_eq!(run(&["video"]), (vec![("/Movies/a.mov".into(), 9), ("/Movies/b.mov".into(), 6), ("/mixed/clip.mp4".into(), 3)], 18));
    assert_eq!(run(&["deps"]), (vec![("/dev/web/node_modules".into(), 8)], 8));
    // Сумма совпадает с тем, что показывает полоска.
    for s in safer_core::kind::breakdown(&t, 0) {
        assert_eq!(safer_core::slice::pieces(&t, &h, &[s.kind.to_string()], 40, false).1, s.size, "{}", s.kind);
    }
}

#[test]
fn refresh_equals_full_scan() {
    let (_d, r) = tmp();
    let (_s, snap) = tmp();
    for i in 0..20 {
        file(format!("{r}/p{i}/x/data.bin"), 2 * M);
        file(format!("{r}/p{i}/y/t.txt"), 100);
    }
    let e = Engine::new(&r, HashSet::new(), format!("{snap}/s").into());
    assert!(e.full_scan());
    fs::remove_dir_all(format!("{r}/p3")).unwrap();
    fs::remove_file(format!("{r}/p4/x/data.bin")).unwrap();
    file(format!("{r}/p5/x/data.bin"), 5 * M);
    file(format!("{r}/p6/new/deep/n.bin"), 3 * M);
    fs::rename(format!("{r}/p7"), format!("{r}/p1/moved")).unwrap();
    let dirs = ["", "/p4/x", "/p5/x", "/p6", "/p1", "/p3/x"];
    e.refresh(dirs.iter().map(|d| (format!("{r}{d}"), false)).collect());
    assert_eq!(flat(&e.tree.read()), flat(&full(&r)));
    // Снимок переживает перезапуск.
    e.save().unwrap();
    let (t, _, _) = Tree::load(&e.snapshot).unwrap();
    assert_eq!(flat(&t), flat(&e.tree.read()));
    // Обрезанный снимок отвергается, а не роняет программу.
    let b = fs::read(&e.snapshot).unwrap();
    fs::write(&e.snapshot, &b[..b.len() / 2]).unwrap();
    assert!(Tree::load(&e.snapshot).is_err());
}

#[test]
fn live_events_arrive() {
    let (_d, r) = tmp();
    let (_s, snap) = tmp();
    file(format!("{r}/a/one.bin"), 2 * M);
    let e = Engine::new(&r, HashSet::new(), format!("{snap}/s").into());
    e.full_scan();
    file(format!("{r}/a/two.bin"), 8 * M);
    let start = std::time::Instant::now();
    while e.tree.read().nodes[0].size < 10 * M as u64 {
        assert!(start.elapsed().as_secs() < 15, "события не дошли");
        std::thread::sleep(std::time::Duration::from_millis(100));
        e.catch_up(0);
    }
    // Изменения, сделанные при закрытом приложении, догоняются по снимку.
    e.save().unwrap();
    drop(e);
    file(format!("{r}/b/three.bin"), 4 * M);
    let e = Engine::new(&r, HashSet::new(), format!("{snap}/s").into());
    assert_eq!(e.restore(), safer_core::engine::Kept::Good);
    let start = std::time::Instant::now();
    while e.tree.read().nodes[0].size < 14 * M as u64 {
        assert!(start.elapsed().as_secs() < 15, "история не дошла");
        std::thread::sleep(std::time::Duration::from_millis(100));
        e.catch_up(0);
    }
}

#[test]
fn old_map_is_shown_and_read_again() {
    use safer_core::engine::{Kept, WEEK};
    let (_d, r) = tmp();
    let (_s, snap) = tmp();
    file(format!("{r}/a/one.bin"), 2 * M);
    let snap = std::path::PathBuf::from(format!("{snap}/s"));
    let e = Engine::new(&r, HashSet::new(), snap.clone());
    e.full_scan();
    // Снимку восемь дней, и за это время папка выросла.
    e.tree.read().save(&snap, 1, now() - WEEK - 86_400).unwrap();
    drop(e);
    file(format!("{r}/a/two.bin"), 8 * M);
    let e = Engine::new(&r, HashSet::new(), snap);
    assert_eq!(e.restore(), Kept::Old);
    assert!(e.ready() && e.tree.read().nodes[0].size < 3 * M as u64, "сначала прежняя карта");
    // Программа не закрывалась неделю: полный скан проходит и без потерянных событий.
    assert_eq!(e.catch_up(i64::MAX / 2), 1);
    assert!(e.tree.read().nodes[0].size >= 10 * M as u64);
    assert!(now() - e.scanned_at.load(std::sync::atomic::Ordering::Relaxed) < 60);
}

#[test]
fn removal_during_a_scan_is_not_lost() {
    let (_d, r) = tmp();
    let (_s, snap) = tmp();
    for i in 0..400 {
        file(format!("{r}/d{}/f{i}/x.bin", i % 20), 10);
    }
    let e = Engine::new(&r, HashSet::new(), format!("{snap}/s").into());
    e.full_scan();
    std::thread::scope(|s| {
        let scans = s.spawn(|| (0..20).for_each(|_| assert!(e.full_scan())));
        for i in 0..20 {
            let p = format!("{r}/d{i}");
            fs::remove_dir_all(&p).unwrap();
            e.removed(&[p]);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        scans.join().unwrap();
    });
    assert_eq!(flat(&e.tree.read()), flat(&full(&r)));
}

#[test]
fn cleaning_stops_between_items() {
    let (_d, h) = tmp();
    for n in ["a", "b"] {
        file(format!("{h}/Library/Caches/com.{n}/c.bin"), 8 * M);
    }
    let items = find(&full(&h), &h, now());
    assert_eq!(items.len(), 2);
    let mut told = vec![];
    let out = clean::clean(&items, &calm(&h), true, &Default::default(), |_, o| {
        // К этому мигу объект уже удалён, поэтому записать его в журнал можно сразу.
        told.push((o.path.clone(), Path::new(&o.path).exists()));
        false
    });
    assert_eq!((out.len(), told), (1, vec![(items[0].path.clone(), false)]));
    assert!(Path::new(&items[1].path).exists());
}

#[test]
fn hurry_lifts_the_background_pace() {
    use safer_core::sys::{Hurry, yield_disk, yielding};
    yield_disk(true);
    assert!(yielding());
    let (a, b) = (Hurry::new(), Hurry::new());
    drop(a);
    assert!(!yielding());
    drop(b);
    assert!(yielding());
    yield_disk(false);
    assert!(!yielding());
}

#[test]
fn junk_only_where_it_is_junk() {
    let (_d, h) = tmp();
    file(format!("{h}/dev/old/node_modules/x.bin"), 8 * M);
    file(format!("{h}/dev/old/package.json"), 10);
    file(format!("{h}/dev/notes/target/movie.bin"), 8 * M); // target без Cargo.toml — чужая папка
    file(format!("{h}/.vscode/ext/node_modules/x.bin"), 8 * M); // расширение редактора
    file(format!("{h}/.vscode/ext/package.json"), 10);
    file(format!("{h}/Library/Caches/com.app/c.bin"), 8 * M);
    file(format!("{h}/Library/Caches/com.apple.thing/c.bin"), 8 * M);
    age(&h, 40);
    file(format!("{h}/dev/fresh/target/x.bin"), 8 * M);
    file(format!("{h}/dev/fresh/Cargo.toml"), 10);
    let v = find(&full(&h), &h, now());
    let got: Vec<_> = v.iter().map(|i| (i.path[h.len()..].to_string(), i.picked)).collect();
    let has = |p: &str| got.iter().find(|g| g.0 == p).map(|g| g.1);
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(has("/dev/old/node_modules"), Some(true));
    assert_eq!(has("/dev/fresh/target"), Some(false));
    assert_eq!(has("/Library/Caches/com.app"), Some(true));
}

fn repo(h: &str) -> String {
    let m = format!("{h}/main");
    fs::create_dir_all(&m).unwrap();
    sh(Path::new(&m), "git init -qb main && git config user.email t@t && git config user.name t && printf '.env\\nnode_modules\\n' > .gitignore && head -c 6000000 /dev/zero > f.bin && git add . && git commit -qm i");
    m
}

#[test]
fn worktrees_are_judged_and_kept_when_dirty() {
    let (_d, h) = tmp();
    let m = repo(&h);
    let mp = Path::new(&m);
    for n in ["clean", "dirty", "env", "locked", "detached"] {
        sh(mp, &format!("git worktree add -q -b {n} ../{n}"));
    }
    file(format!("{h}/dirty/new.txt"), 5);
    file(format!("{h}/env/.env"), 5);
    file(format!("{h}/clean/node_modules/x"), 5);
    sh(mp, "git worktree lock ../locked");
    sh(&Path::new(&h).join("detached"), "git checkout -q --detach && git commit -q --allow-empty -m lost");
    age(&h, 10);
    let mut v = find(&full(&h), &h, now());
    judge_worktrees(&mut v, &Default::default(), now());
    let level = |n: &str| v.iter().find(|i| i.path == format!("{h}/{n}")).unwrap();
    assert_eq!(level("clean").level, Level::Safe, "{:?}", level("clean"));
    assert_eq!(level("dirty").level, Level::Review);
    assert_eq!(level("env").level, Level::Review);
    assert_eq!(level("env").why[0].code, "wt.ignored");
    assert_eq!(level("locked").level, Level::Blocked);
    assert_eq!(level("detached").why[0].code, "wt.detached");
    assert!(v.iter().all(|i| !i.picked), "worktree не должен отмечаться сам");

    // Между показом и удалением в чистом дереве появилась работа: не трогаем.
    let clean_item = level("clean").clone();
    file(format!("{h}/clean/work.txt"), 5);
    let o = clean::clean(std::slice::from_ref(&clean_item), &calm(&h), true, &Default::default(), |_, _| true);
    assert_eq!(o[0].error.as_ref().unwrap().code, "err.changed");
    assert!(Path::new(&format!("{h}/clean/f.bin")).exists());
    let o = clean::clean(&[level("locked").clone()], &calm(&h), true, &Default::default(), |_, _| true);
    assert!(o[0].error.is_some());
    // Несохранённую работу нельзя стереть безвозвратно, даже если попросили.
    let o = clean::clean(&[level("dirty").clone(), level("detached").clone()], &calm(&h), true, &Default::default(), |_, _| true);
    assert!(o.iter().all(|o| o.error.as_ref().unwrap().code == "err.only_trash"));
    // Без новой работы удаляется, ветка в основном репозитории остаётся.
    fs::remove_file(format!("{h}/clean/work.txt")).unwrap();
    let o = clean::clean(&[clean_item], &calm(&h), true, &Default::default(), |_, _| true);
    assert_eq!(o[0].error, None);
    assert!(!Path::new(&format!("{h}/clean")).exists());
    assert!(git::git(&m, &["rev-parse", "clean"]).is_ok());
    assert!(!git::git(&m, &["worktree", "list"]).unwrap().contains("/clean "));
}

#[test]
fn dangerous_paths_are_refused() {
    let (_d, h) = tmp();
    let (_o, other) = tmp();
    file(format!("{h}/p/.git/objects/x"), 5);
    file(format!("{h}/Library/Caches/a/x"), 5);
    file(format!("{other}/victim/x"), 5);
    std::os::unix::fs::symlink(&other, format!("{h}/link")).unwrap();
    for p in [
        "/", "/System", "/usr/bin", &other, &h, &format!("{h}/"), &format!("{h}/Library"),
        &format!("{h}/Documents"), &format!("{h}/Library/Caches"), &format!("{h}/p/.git"),
        &format!("{h}/p/.git/objects"), &format!("{h}/p/../p"), &format!("{h}/link/victim"), "p",
        &format!("{h}/.ssh"), &format!("{h}/Library/Keychains/a"),
    ] {
        assert!(clean::check_path(p, &h).is_err(), "разрешён {p}");
    }
    assert!(clean::check_path(&format!("{h}/Library/Caches/a"), &h).is_ok());
    // Ссылка сама по себе удаляется, то, на что она указывает, — нет.
    clean::erase(&format!("{h}/link")).unwrap();
    assert!(Path::new(&format!("{other}/victim/x")).exists());
}

#[test]
fn replaced_or_tracked_is_refused() {
    let (_d, h) = tmp();
    let m = repo(&h);
    file(format!("{m}/node_modules/x.bin"), 8 * M);
    file(format!("{m}/package.json"), 2);
    let find_it = || find(&full(&h), &h, now()).into_iter().find(|i| i.kind == Kind::Artifact).unwrap();
    let i = find_it();
    fs::rename(format!("{m}/node_modules"), format!("{m}/keep")).unwrap();
    file(format!("{m}/node_modules/mine.txt"), 8 * M);
    let o = clean::clean(&[i], &calm(&h), true, &Default::default(), |_, _| true);
    assert_eq!(o[0].error.as_ref().unwrap().code, "err.replaced");
    sh(Path::new(&m), "git add -f node_modules");
    let o = clean::clean(&[find_it()], &calm(&h), true, &Default::default(), |_, _| true);
    assert_eq!(o[0].error.as_ref().unwrap().code, "err.tracked");
    assert!(Path::new(&format!("{m}/node_modules/mine.txt")).exists());
}

#[test]
fn erases_read_only_cache() {
    let (_d, h) = tmp();
    file(format!("{h}/go/pkg/mod/a/b.go"), 5);
    sh(Path::new(&h), "chmod -R a-w go/pkg/mod/a");
    clean::erase(&format!("{h}/go/pkg/mod/a")).unwrap();
    assert!(!Path::new(&format!("{h}/go/pkg/mod/a")).exists());
}

#[test]
fn content_kinds_and_repos() {
    let (_d, h) = tmp();
    file(format!("{h}/p/.git/pack.bin"), 2 * M);
    file(format!("{h}/p/package.json"), 100);
    file(format!("{h}/p/node_modules/a/i.js"), 3 * M);
    file(format!("{h}/p/v.mp4"), 4 * M);
    file(format!("{h}/p/s.TS"), 40_000);
    let t = full(&h);
    let b = kind::breakdown(&t, 0);
    let get = |k: &str| b.iter().find(|s| s.kind == k).map_or(0, |s| s.size);
    assert_eq!((get("git"), get("deps"), get("video")), (2 * M as u64, 3 * M as u64, 4 * M as u64));
    assert!(get("code") > 30_000);
    let r = kind::repos(&t, &h);
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].git, r[0].deps, r[0].stack.clone()), (2 * M as u64, 3 * M as u64, vec!["JavaScript"]));
}

/// Дерево из путей с размерами в гигабайтах, без настоящих файлов.
fn synthetic(items: &[(&str, u64, u16)]) -> Tree {
    let mut t = Tree { root_path: "/".into(), nodes: vec![Node::new(NONE, F_DIR)], ..Default::default() };
    for (path, gb, flags) in items {
        let mut cur = 0;
        for part in path.split('/').filter(|p| !p.is_empty()) {
            cur = t.nodes.iter().enumerate()
                .position(|(i, n)| i > 0 && n.parent == cur && t.name(i as u32) == part)
                .map(|i| i as u32)
                .unwrap_or_else(|| {
                    t.nodes.push(Node::new(cur, F_DIR));
                    let id = t.nodes.len() as u32 - 1;
                    t.set_name(id, part);
                    id
                });
        }
        t.nodes[cur as usize].size += gb * 1_000_000_000;
        t.nodes[cur as usize].flags |= flags;
    }
    t.link_and_sum();
    t
}

#[test]
fn growth_names_the_projects_folder() {
    let h = "/Users/u";
    let before = synthetic(&[
        ("/Users/u/claude-projects/a/src", 1, 0),
        ("/Users/u/claude-projects/b/src", 1, 0),
        ("/Users/u/Movies", 100, 0),
    ]);
    let after = synthetic(&[
        ("/Users/u/claude-projects/a/src", 1, 0),
        ("/Users/u/claude-projects/a", 0, F_CARGO),
        ("/Users/u/claude-projects/a/target", 30, 0),
        ("/Users/u/claude-projects/b/src", 1, 0),
        ("/Users/u/claude-projects/b", 0, F_PKGJSON),
        ("/Users/u/claude-projects/b/node_modules", 28, 0),
        ("/Users/u/Movies", 101, 0),
    ]);
    let g = grow::compare(&after, &grow::snapshot(&before, &[]), h, 5_000_000_000, &[]);
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0].path, "/Users/u/claude-projects");
    assert_eq!((g[0].before / 1_000_000_000, g[0].now / 1_000_000_000), (2, 60));
    assert_eq!(g[0].causes[0].kind, Some("build"));
    assert_eq!(g[0].causes[0].name, "a/target");
    let rule = grow::Rule::default();
    assert!(rule.fires(g[0].before, g[0].now));
    // Обычный рост большой папки — не тревога.
    assert!(!rule.fires(100_000_000_000, 106_000_000_000));
    // Исключённая папка не считается ни сама, ни в папке над ней.
    let quiet = ["/Users/u/claude-projects/a/target".to_string()];
    let q = grow::compare(&after, &grow::snapshot(&before, &quiet), h, 5_000_000_000, &quiet);
    assert_eq!(q.len(), 1, "{q:?}");
    assert_eq!(q[0].path, "/Users/u/claude-projects/b");
    let all = ["/Users/u/claude-projects".to_string()];
    assert!(grow::compare(&after, &grow::snapshot(&before, &all), h, 5_000_000_000, &all).is_empty());
}

#[test]
fn growth_stops_at_repository() {
    let h = "/Users/u";
    let before = synthetic(&[("/Users/u/dev/app/src", 1, 0), ("/Users/u/dev/app/.git", 1, 0)]);
    let after = synthetic(&[
        ("/Users/u/dev/app/src", 1, 0),
        ("/Users/u/dev/app/.git", 1, 0),
        ("/Users/u/dev/app/data/x/y", 20, 0),
    ]);
    let g = grow::compare(&after, &grow::snapshot(&before, &[]), h, 5_000_000_000, &[]);
    assert_eq!((g[0].path.as_str(), g[0].repo), ("/Users/u/dev/app", true));
    assert_eq!(g[0].causes[0].name, "data/x/y");
}

#[test]
fn history_series_and_baselines() {
    let mut h = History::memory().unwrap();
    for i in 0..5000 {
        h.record("disk", i * 600, i as u64).unwrap();
    }
    let s = h.series("disk", 0, 300).unwrap();
    assert!(s.len() <= 301 && s.len() > 250);
    assert_eq!(s.last().unwrap(), &Point { ts: 4999 * 600, value: 4999 });
    assert!(h.series("нет", 0, 10).unwrap().is_empty());
    let day = 86_400;
    for d in 0..40 {
        for q in 0..4 {
            h.record_dirs(d * day + q * day / 4, &[("/a".into(), d as u64)]).unwrap();
        }
    }
    let last = 39 * day + 3 * day / 4;
    assert_eq!(h.dirs_at(last - day).unwrap().unwrap().0, last - day);
    assert_eq!(h.dirs_at(20 * day + 5).unwrap().unwrap().1, vec![("/a".into(), 20)]);
    let pts: Vec<Point> = (0..20).map(|i| Point { ts: i * day, value: i as u64 * 1_000_000_000 }).collect();
    assert_eq!(forecast(&pts, 10_000_000_000), Forecast::Full { days: 10, per_day: 1_000_000_000 });
    assert_eq!(forecast(&pts[..2], 10_000_000_000), Forecast::Early { days: 2 });
    assert_eq!(forecast(&[], 10_000_000_000), Forecast::Early { days: 3 });
    let flat: Vec<Point> = pts.iter().map(|p| Point { ts: p.ts, value: 5 }).collect();
    assert_eq!(forecast(&flat, 10_000_000_000), Forecast::Steady);
}

#[test]
fn volume_and_disk_sizes_agree() {
    let data = safer_core::sys::volume_used(DATA_VOLUME).unwrap();
    let disk = safer_core::sys::disk_space(DATA_VOLUME).unwrap();
    assert!(data > 0 && data < disk.used, "{data} {disk:?}");
    assert_eq!(safer_core::sys::volume_used("/нет такого"), None);
}

#[test]
fn rules_follow_the_chosen_criteria() {
    const G: u64 = 1_000_000_000;
    let r = |gb, percent, both| grow::Rule { gb, percent, both, hours: 24 }.tidy();
    assert!(r(5.0, 50, true).fires(10 * G, 15 * G));
    assert!(!r(5.0, 50, true).fires(20 * G, 26 * G));
    assert!(r(5.0, 50, false).fires(20 * G, 26 * G));
    assert!(r(5.0, 50, false).fires(2 * G, 3 * G));
    assert!(!r(5.0, 50, false).fires(1_000, 2_000), "мелочь не тревожит");
    assert!(r(5.0, 50, true).fires(0, 6 * G), "новая папка");
    assert!(!r(1.0, 0, true).fires(9 * G, 8 * G));
}

#[test]
fn busy_folder_is_read_once_and_snapshot_is_not_rewritten() {
    let (_d, r) = tmp();
    let (_s, snap) = tmp();
    file(format!("{r}/a/one.bin"), 2 * M);
    let e = Engine::new(&r, HashSet::new(), format!("{snap}/s").into());
    e.full_scan();
    std::thread::sleep(std::time::Duration::from_secs(2));
    e.catch_up(0);
    for i in 0..300 {
        file(format!("{r}/a/f{i}.bin"), 100);
        if i % 100 == 0 {
            std::thread::sleep(std::time::Duration::from_millis(1100));
            e.collect();
        }
    }
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert!(e.catch_up(0) <= 3);
    assert_eq!(e.tree.read().nodes[0].files, 301);
    let written = || fs::metadata(&e.snapshot).unwrap().modified().unwrap();
    let was = written();
    e.save_if_older(3600).unwrap();
    assert_eq!(written(), was);
    e.save_if_older(0).unwrap();
    let now = written();
    assert!(now > was);
    e.save_if_older(0).unwrap();
    assert_eq!(written(), now, "без изменений снимок не переписывается");
}

#[test]
fn agents_are_measured_by_part_and_project() {
    let h = "/Users/u";
    let t = synthetic(&[
        ("/Users/u/.claude/projects/-Users-u-dev-my-app-v2", 8, 0),
        ("/Users/u/.claude/projects/-Users-u-gone", 1, 0),
        ("/Users/u/.claude/plugins", 1, 0),
        ("/Users/u/Library/Caches/claude-cli-nodejs/x", 2, 0),
        ("/Users/u/.codex/sessions/2026", 6, 0),
        ("/Users/u/.codex/worktrees/a/app", 3, 0),
        ("/Users/u/dev/my", 1, 0),
        ("/Users/u/dev/my.app-v2/.claude/worktrees/fix", 4, 0),
    ]);
    const G: u64 = 1_000_000_000;
    let wt = [
        ("/Users/u/dev/my.app-v2/.claude/worktrees/fix".to_string(), 4 * G),
        ("/Users/u/.codex/worktrees/a/app".to_string(), 3 * G),
        ("/Users/u/dev/my.app-v2/.claude/worktrees/fix/.claude/worktrees/deep".to_string(), 2 * G),
        ("/Users/u/dev/other-wt".to_string(), 9 * G),
    ];
    let a = agents::find(&t, h, &wt);
    let names: Vec<_> = a.iter().map(|x| (x.id, x.size / G)).collect();
    assert_eq!(names, [("claude", 16), ("codex", 9)], "{a:?}");
    let part = |i: usize, k: &str| a[i].parts.iter().find(|p| p.kind == k).map_or(0, |p| p.size / G);
    assert_eq!((part(0, "history"), part(0, "worktrees"), part(0, "cache")), (9, 4, 2));
    assert_eq!((part(1, "history"), part(1, "worktrees")), (6, 3));
    assert_eq!(a[0].projects[0].project.as_deref(), Some("/Users/u/dev/my.app-v2"));
    assert_eq!(a[0].projects[1].project, None);
    // Старая история попадает в находки, но сама не отмечается.
    let j = find(&t, h, 60 * 86_400);
    let i = j.iter().find(|i| i.kind == Kind::AgentHistory).unwrap();
    assert!(!i.picked && i.level == Level::Review && i.what.code == "what.agent_history");
}

#[test]
fn app_leftovers_match_exactly() {
    let (_d, h) = tmp();
    let l = format!("{h}/Library");
    file(format!("{h}/Applications/Foo.app/Contents/x.bin"), 2 * M);
    file(format!("{l}/Caches/com.acme.foo/c.bin"), 2 * M);
    file(format!("{l}/Caches/com.acme.foobar/c.bin"), 2 * M);
    file(format!("{l}/Preferences/com.acme.foo.plist"), 10);
    file(format!("{l}/Application Support/Foo/doc.bin"), 2 * M);
    let t = full(&h);
    assert_eq!(apps::bundles(&t, &h).len(), 1);
    let other = |id: &str, n: &str| (id.to_string(), n.to_string());
    let get = |others: &[(String, String)]| apps::existing(&t, apps::pieces(&h, "com.acme.foo", "Foo", others));
    let v = get(&[other("com.acme.foobar", "Foobar")]);
    let paths: Vec<_> = v.iter().map(|p| (&p.path[l.len()..], p.data)).collect();
    assert_eq!(paths, [("/Caches/com.acme.foo", false), ("/Preferences/com.acme.foo.plist", false), ("/Application Support/Foo", true)]);
    // Имя общее с другой программой: папку по имени не трогаем.
    assert_eq!(get(&[other("com.acme.foopro", "Foo Pro")]).len(), 2);
    assert_eq!(get(&[other("org.foo.helper", "Helper")]).len(), 2);
    // Вторая копия того же приложения: остатки нужны ей.
    assert!(get(&[other("com.acme.foo", "Foo")]).is_empty());
    assert!(apps::pieces(&h, "../..", "..", &[]).is_empty());
    assert!(!apps::removable("com.apple.Safari") && apps::removable("com.acme.foo"));
    let app = format!("{h}/Applications/Foo.app");
    let ino = std::os::unix::fs::MetadataExt::ino(&fs::metadata(&app).unwrap());
    assert_eq!(apps::check_app(&app, &h, ino), Ok(()));
    assert!(apps::check_app(&app, &h, ino + 1).is_err());
    assert!(apps::check_app(&format!("{h}/dev/Foo.app"), &h, ino).is_err());
    assert!(apps::check_app("/System/Applications/Mail.app", &h, ino).is_err());
}

#[test]
fn cloud_keeps_the_original_until_confirmed() {
    use cloud::Sent;
    use std::cell::{Cell, RefCell};
    let (_d, h) = tmp();
    let (root, src) = (format!("{h}/cloud"), format!("{h}/Movies/trip"));
    fs::create_dir_all(&root).unwrap();
    file(format!("{src}/a.bin"), 3 * M);
    file(format!("{src}/sub/b.bin"), M);
    let copies = || fs::read_dir(format!("{root}/Cull Desktop")).unwrap().count();
    // Облако подтверждает не сразу: прогресс растёт и доходит до конца.
    let round = Cell::new(0);
    let seen = RefCell::new(vec![]);
    let ask = |p: &Path| match (p.ends_with("a.bin"), round.get()) {
        (true, 0) => Sent::Waiting(0.5),
        (false, 0..=2) => Sent::Waiting(0.0),
        _ => Sent::Done,
    };
    let m = cloud::send(&src, &root, ask, || round.set(round.get() + 1), || false, |p| seen.borrow_mut().push(p.sent)).unwrap();
    assert_eq!(m.size, 4 * M as u64);
    let seen = seen.into_inner();
    assert!(seen.is_sorted() && seen.contains(&(3 * M as u64 / 2)) && *seen.last().unwrap() == m.size, "{seen:?}");
    assert!(Path::new(&format!("{src}/sub/b.bin")).exists() && Path::new(&format!("{}/sub/b.bin", m.to)).exists());
    // Ошибка облака и отмена: копию убираем, оригинал и прежняя выгрузка на месте.
    let fail = cloud::send(&src, &root, |_| Sent::Failed("нет места".into()), || {}, || false, |_| {});
    assert_eq!(fail.unwrap_err().code, "err.os");
    let stop = cloud::send(&src, &root, |_| Sent::Waiting(0.0), || {}, || true, |_| {});
    assert_eq!(stop.unwrap_err().code, "cloud.cancelled");
    assert_eq!(copies(), 1);
    assert!(Path::new(&format!("{src}/a.bin")).exists());
    // Оригинал изменили во время отправки.
    let edited = cloud::send(&src, &root, |_| Sent::Done, || file(format!("{src}/a.bin"), 2 * M), || false, |_| {});
    assert_eq!(edited.unwrap_err().code, "cloud.changed");
    // Обычный локальный файл облаком не считается отправленным.
    assert_eq!(cloud::ask(Path::new(&format!("{src}/a.bin"))), Sent::Waiting(0.0));
    // Один файл, и имя уже занято.
    let one = format!("{h}/Movies/one.mov");
    file(&one, M);
    file(format!("{root}/Cull Desktop/one.mov"), 5);
    let m = cloud::send(&one, &root, |_| Sent::Done, || {}, || false, |_| {}).unwrap();
    assert!(m.to.ends_with("/one 2.mov"));
    // Репозиторий и папка с ним уходят архивом или, по выбору человека, обычной папкой.
    file(format!("{h}/dev/app/.git/HEAD"), 5);
    file(format!("{h}/dev/app/big.bin"), M);
    file(format!("{h}/Library/x/big.bin"), M);
    file(format!("{h}/Pictures/a.photoslibrary/db"), M);
    file(format!("{h}/.Trash/old"), M);
    let t = full(&h);
    let see = |p: &str| {
        cloud::check_source(&t, &format!("{h}/{p}"), &h).map(|p| (p.pack, p.folder, p.live, p.notes)).map_err(|e| e.code)
    };
    assert_eq!(see("Movies/trip"), Ok((false, true, false, vec![])));
    assert_eq!((see("dev"), see("dev/app")), (Ok((true, true, false, vec![])), Ok((true, true, false, vec![]))));
    // Остальное тоже можно, но с предупреждением или только архивом.
    assert_eq!(see("dev/app/big.bin"), Ok((false, true, false, vec!["cloud.part"])));
    assert_eq!(see("Library/x/big.bin"), Ok((true, false, true, vec!["cloud.not_personal"])));
    assert_eq!(see("Pictures/a.photoslibrary"), Ok((true, false, true, vec![])));
    assert_eq!(see(".Trash/old"), Err("err.in_trash"));
    assert_eq!(see("dev/app/.git"), Err("err.inside_git"));
    // Ссылки в обычную папку не попадают, и об этом известно заранее.
    std::os::unix::fs::symlink("a.bin", format!("{src}/link")).unwrap();
    let count = |p: &str| {
        let mut plan = cloud::Plan::default();
        plan.count(p).unwrap();
        (plan.pack, plan.files, plan.links)
    };
    assert_eq!((count(&src), count(&one)), ((true, 2, 1), (false, 1, 0)));
    let app = format!("{h}/dev/app");
    let m = cloud::send(&app, &root, |_| Sent::Done, || {}, || false, |_| {}).unwrap();
    assert!(Path::new(&format!("{}/.git/HEAD", m.to)).exists());
    let m = cloud::send(&src, &root, |_| Sent::Done, || {}, || false, |_| {}).unwrap();
    assert!(!Path::new(&format!("{}/link", m.to)).is_symlink() && Path::new(&format!("{src}/link")).is_symlink());
    // Файл, который облако не берёт: не ждём вечно, оригинал на месте.
    let no = cloud::send(&src, &root, |_| Sent::Refused, || {}, || false, |_| {}).unwrap_err();
    assert_eq!((no.code, no.args["name"].as_str()), ("cloud.excluded", "a.bin"));
    file(format!("{root}/Cull Desktop/app.tar.gz"), 5);
    file(format!("{h}/app.tar.gz"), M);
    let m = cloud::send(&format!("{h}/app.tar.gz"), &root, |_| Sent::Done, || {}, || false, |_| {}).unwrap();
    assert!(m.to.ends_with("/app 2.tar.gz"));
    // Два файла с одним именем, отправленные разом, не ложатся в один.
    file(format!("{h}/one/same.bin"), M);
    file(format!("{h}/two/same.bin"), 2 * M);
    let both = std::sync::Barrier::new(2);
    let to = std::thread::scope(|s| {
        ["one", "two"].map(|d| {
            let (both, src, root) = (&both, format!("{h}/{d}/same.bin"), &root);
            s.spawn(move || {
                both.wait();
                cloud::send(&src, root, |_| Sent::Done, || {}, || false, |_| {}).unwrap()
            })
        }).map(|j| j.join().unwrap())
    });
    assert_ne!(to[0].to, to[1].to);
    assert_eq!(to.map(|m| std::fs::metadata(m.to).unwrap().len()), [M as u64, 2 * M as u64]);
    assert_eq!(cloud::bring(Path::new(&m.to)), Ok(1.0));
    assert_eq!(cloud::bring(Path::new("/нет")).unwrap_err().code, "cloud.lost");
}

#[test]
fn finished_worktrees_are_told_apart() {
    let (_d, h) = tmp();
    let m = repo(&h);
    let mp = Path::new(&m);
    let work = |n: &str| {
        sh(mp, &format!("git worktree add -q -b {n} ../{n}"));
        sh(&Path::new(&h).join(n), &format!("echo {n} > {n}.txt && git add . && git commit -qm {n}"));
    };
    for n in ["joined", "squashed", "open", "stashed"] {
        work(n);
    }
    sh(mp, "git merge -q joined && git merge -q --squash squashed && git commit -qm s && git merge -q -m x stashed");
    sh(&Path::new(&h).join("stashed"), "echo x >> stashed.txt && git stash -q");
    let objects = || String::from_utf8(Command::new("/usr/bin/git").args(["-C", &m, "count-objects"]).output().unwrap().stdout).unwrap();
    let before = objects();
    let see = |n: &str| git::inspect(&format!("{h}/{n}"));
    assert_eq!(see("joined").merged.as_deref(), Some("main"));
    assert!(see("joined").done() && see("squashed").done());
    assert!(!see("open").done() && see("open").clean() && see("open").unpushed == 1, "{:?}", see("open"));
    // Копия .env из основного репозитория не держит, своя держит.
    sh(mp, "echo .env > .git/info/exclude && echo A=1 > .env");
    sh(&Path::new(&h).join("joined"), "echo A=1 > .env && ln -s /tmp .cachelink && echo .cachelink >> ../main/.git/info/exclude");
    assert!(see("joined").done(), "{:?}", see("joined"));
    sh(&Path::new(&h).join("joined"), "echo B=2 > .env");
    assert_eq!(see("joined").ignored, [".env"]);
    sh(&Path::new(&h).join("joined"), "rm .env .cachelink");
    assert_eq!((see("stashed").stashes, see("stashed").done()), (1, false));
    assert_eq!(objects(), before, "проверка не должна писать в репозиторий");
    age(&h, 10);
    let mut v = find(&full(&h), &h, now());
    judge_worktrees(&mut v, &Default::default(), now());
    let mut done: Vec<_> = v.iter().filter(|i| i.done).map(|i| i.path[h.len() + 1..].to_string()).collect();
    done.sort();
    assert_eq!(done, ["joined", "squashed"]);
    // После показа в дереве появился коммит, которого нет в main.
    let i = v.iter().find(|i| i.path.ends_with("/joined")).unwrap();
    sh(&Path::new(&h).join("joined"), "echo new > new.txt && git add . && git commit -qm new");
    assert_eq!(clean::check_item(i, &h).unwrap_err().code, "err.changed");
    // Программа, которая работает внутри, видна.
    let mut p = Command::new("/bin/sleep").arg("5").current_dir(format!("{h}/squashed")).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(safer_core::sys::working_dirs().contains(&(format!("{h}/squashed"), "sleep".into())));
    p.kill().unwrap();
    p.wait().unwrap();
}

#[test]
fn auto_clean_takes_only_what_the_rule_allows() {
    let (_d, h) = tmp();
    file(format!("{h}/Library/Caches/old.app/c"), 9 * M);
    file(format!("{h}/.Trash/x.bin"), 9 * M);
    file(format!("{h}/.claude/projects/-a/s.jsonl"), 9 * M);
    age(&h, 60);
    file(format!("{h}/Library/Caches/new.app/c"), 12 * M);
    file(format!("{h}/Library/Caches/busy.app/c"), 20 * M);
    let mut v = find(&full(&h), &h, now());
    v.iter_mut().filter(|i| i.path.ends_with("busy.app")).for_each(|i| i.busy = Some("Busy".into()));
    let pick = |days, free_gb, free| {
        let r = auto::Auto { on: true, days, free_gb };
        auto::choose(&v, &r, free, now()).iter().map(|i| i.title.clone()).collect::<Vec<_>>()
    };
    assert_eq!(pick(30, 0, 0), ["old.app"]);
    assert_eq!(pick(0, 30, 40_000_000_000), Vec::<String>::new());
    // Не хватает 10 МБ: берём самое крупное и останавливаемся.
    assert_eq!(pick(0, 30, 29_990_000_000), ["new.app"]);
    assert_eq!(pick(0, 30, 0), ["new.app", "old.app"]);
    assert!(!auto::Auto::default().on);
    // Внутри worktree ничего не трогаем.
    let mut tree = v[0].clone();
    (tree.kind, tree.path) = (Kind::Worktree, format!("{h}/Library/Caches/old.app"));
    let mut inner = v.iter().find(|i| i.title == "old.app").unwrap().clone();
    inner.path += "/node_modules";
    let r = auto::Auto { on: true, days: 30, free_gb: 0 };
    assert!(auto::choose(&[tree, inner], &r, 0, now()).is_empty());
}

#[test]
fn journal_brings_things_back() {
    let (_d, h) = tmp();
    let (at, back) = (format!("{h}/dev/a/target"), format!("{h}/bin/target"));
    file(format!("{back}/x"), 5);
    let ino = std::os::unix::fs::MetadataExt::ino(&fs::metadata(&back).unwrap());
    let mut j = History::memory().unwrap();
    let ok = |back| clean::Outcome { path: at.clone(), size: 5, error: None, soft: vec![], back };
    let bad = clean::Outcome { path: "/z".into(), size: 1, error: Some("err.gone".into()), soft: vec![], back: None };
    j.add_removed(now(), "clean", &[ok(Some((back.clone(), ino))), bad, ok(None)]).unwrap();
    let list = j.removed(10).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].back, None);
    let r = &list[1];
    assert_eq!((r.back.as_deref(), r.ino), (Some(back.as_str()), ino));
    assert_eq!(clean::restore(&at, &back, ino + 1).unwrap_err().code, "journal.gone");
    file(format!("{at}/new"), 5);
    assert_eq!(clean::restore(&at, &back, ino).unwrap_err().code, "journal.taken");
    fs::remove_dir_all(format!("{h}/dev")).unwrap();
    assert_eq!(clean::restore(&at, &back, ino), Ok(()));
    assert!(Path::new(&format!("{at}/x")).exists() && !Path::new(&back).exists());
    j.set_restored(r.id, 7).unwrap();
    assert_eq!(j.removed(10).unwrap()[1].restored, Some(7));
}

#[test]
fn shrinking_names_the_narrowest_folder() {
    let h = "/Users/u";
    let before: Vec<(String, u64)> = [("/", 100), ("/Users/u", 90), ("/Users/u/dev", 50), ("/Users/u/dev/app", 40), ("/Users/u/Movies", 30)]
        .map(|(p, g)| (p.to_string(), g * 1_000_000_000)).into();
    let t = synthetic(&[("/Users/u/dev/app", 5, 0), ("/Users/u/dev/lib", 10, 0), ("/Users/u/Movies", 30, 0)]);
    let v = grow::shrunk(&t, &before, h, 1_000_000_000);
    assert_eq!(v.iter().map(|g| (g.path.as_str(), g.now / 1_000_000_000)).collect::<Vec<_>>(), [("/Users/u/dev/app", 5)]);
}

#[test]
fn duplicates_are_exact_and_one_copy_stays() {
    let (_d, h) = tmp();
    let m = 12 * M;
    file(format!("{h}/a/film.mov"), m);
    fs::copy(format!("{h}/a/film.mov"), format!("{h}/a/clone.mov")).unwrap(); // клон APFS места не занимает
    file(format!("{h}/b/film copy.mov"), m);
    let mut other = vec![7u8; m];
    other[m / 2 + 5] = 1; // отличие только в середине
    fs::write(format!("{h}/b/other.mov"), other).unwrap();
    file(format!("{h}/dev/p/.git/HEAD"), 5);
    file(format!("{h}/dev/p/film.mov"), m);
    file(format!("{h}/Library/film.mov"), m);
    let sets = dupes::candidates(&full(&h), &h);
    let last = std::cell::Cell::new((0, 0));
    let g = dupes::find(&sets, || false, |a, b| last.set((a, b))).unwrap();
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!((g[0].size, g[0].copies.len()), (m as u64, 2));
    assert_eq!(last.get().0, last.get().1);
    assert_eq!(dupes::find(&sets, || true, |_, _| {}).unwrap_err().code, "dupes.stopped");
    let all: Vec<String> = g[0].copies.iter().map(|c| c.path.clone()).collect();
    assert_eq!(dupes::removable(&g, &all).unwrap_err().code, "dupes.keep_one");
    assert_eq!(dupes::removable(&g, &all[1..]).unwrap().len(), 1);
    // Оставшуюся копию изменили: вторую уже не трогаем.
    file(&all[0], 5);
    assert!(dupes::removable(&g, &all[1..]).is_err());
}

#[test]
fn guard_looks_again_before_deleting() {
    let (_d, h) = tmp();
    let codes = |r: Result<(), safer_core::guard::Refusal>| match r {
        Ok(()) => vec![],
        Err(r) => { let mut v = vec![r.main.code]; v.extend(r.soft.iter().map(|m| m.code)); v }
    };
    // Карта отмечает защищённое и всё внутри него, но не папки над ним.
    let shield = Shield { own: vec![format!("{h}/dear")], ..Default::default() };
    let covers = |p: &str| shield.covers(&format!("{h}{p}"), &h);
    assert!(covers("/dear") && covers("/dear/x/y") && covers("/.ssh/id") && covers("/Pictures"));
    assert!(!covers("") && !covers("/dearest") && !covers("/Library") && !covers("/.sshx"));
    let g = Guard::new(&h, Shield { own: vec![format!("{h}/dear")], ..Default::default() });
    let see = |p: &str| codes(g.check(&format!("{h}/{p}"), How::ALL, &[]));

    // Свежее, старое и открытое.
    file(format!("{h}/box/a.bin"), 10);
    assert_eq!(see("box"), ["err.recent", "err.recent"]);
    assert!(g.check(&format!("{h}/box"), How::ALL, &["err.recent".into()]).is_ok());
    age(&h, 3);
    assert!(see("box").is_empty());
    file(format!("{h}/held/deep/a.bin"), 10);
    let open = format!("{h}/held/deep/a.bin");
    let mut kid = Command::new("/usr/bin/tail").args(["-f", &open]).stdout(std::process::Stdio::null()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let late = Guard::new(&h, Shield::default());
    let r = late.check(&format!("{h}/held"), How::ALL, &["err.recent".into()]).unwrap_err();
    kid.kill().unwrap();
    kid.wait().unwrap();
    assert_eq!((r.main.code, r.main.args["name"].as_str(), r.soft.len()), ("err.open", "tail", 0));

    // Защищённое: своё, по месту и по имени, в обе стороны вложенности.
    for (p, code) in [("dear/x/a", "shield.own"), (".ssh/config", "shield.keys"), ("Pictures/a.jpg", "shield.photos"),
        ("old/pass.kdbx", "shield.keys"), ("work/Shots.photoslibrary/db/x", "shield.photos"), ("proj/data.sqlite", "shield.bases")] {
        file(format!("{h}/{p}"), 10);
        let top = p.split('/').next().unwrap();
        assert_eq!(see(top), [code], "{p}");
    }
    assert_eq!(see("dear/x"), ["shield.own"]);
    file(format!("{h}/node/node_modules/lib/test.db"), 10);
    age(&h, 3);
    assert!(see("node").is_empty(), "тестовая база внутри зависимостей");
    let off = Guard::new(&h, Shield { bases: false, ..Default::default() });
    assert!(off.check(&format!("{h}/proj"), How::ALL, &[]).is_ok());

    // Репозиторий: сервер есть, но не всё отправлено.
    let r = format!("{h}/repos/app");
    fs::create_dir_all(&r).unwrap();
    let at = Path::new(&r);
    sh(at, "git init -q -b main . && git config user.email a@b.c && git config user.name a && echo 1 > f && git add . && git commit -qm 1");
    age(&h, 3);
    assert_eq!(see("repos"), ["err.no_server", "err.no_server"]);
    sh(at, "git init -q --bare ../../server.git && git remote add origin ../../server.git && git push -q -u origin main");
    age(&h, 3);
    assert!(see("repos").is_empty());
    assert!(git::on_server(&r, &h) && git::on_server(&format!("{r}/f"), &h));
    sh(at, "echo KEY > .env && echo .env > .git/info/exclude && echo 2 > f && git commit -qam 2");
    age(&h, 3);
    let e = g.check(&format!("{h}/repos"), How::ALL, &[]).unwrap_err();
    assert_eq!((e.main.code, e.main.args["files"].as_str(), e.main.args["commits"].as_str()), ("err.unsaved", "1", "1"));
    assert!(!git::on_server(&r, &h) && !git::on_server(&format!("{r}/f"), &h));
    // Согласие с одной причиной не распространяется на другую.
    assert!(g.check(&format!("{h}/repos"), How::ALL, &["err.recent".into()]).is_err());
    assert!(g.check(&format!("{h}/repos"), How::ALL, &["err.unsaved".into()]).is_ok());
}

#[test]
fn time_machine_dates_are_read() {
    let (_d, h) = tmp();
    let p = format!("{h}/tm.plist");
    fs::write(&p, r#"<?xml version="1.0"?><plist version="1.0"><dict><key>Destinations</key><array><dict><key>SnapshotDates</key><array><date>2026-01-02T00:00:00Z</date><date>2026-01-05T00:00:00Z</date></array></dict></array></dict></plist>"#).unwrap();
    assert_eq!(safer_core::copies::last_backup(&p), Some(1767571200));
    assert_eq!(safer_core::copies::last_backup("/none"), None);
}
