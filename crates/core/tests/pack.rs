//! Репозиторий уезжает одним архивом и возвращается точно таким же.
use safer_core::{git, pack::*};
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

fn sh(dir: &Path, line: &str) -> String {
    let o = Command::new("/bin/sh").args(["-c", line]).current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_AUTHOR_NAME", "a").env("GIT_AUTHOR_EMAIL", "a@example.com")
        .env("GIT_COMMITTER_NAME", "a").env("GIT_COMMITTER_EMAIL", "a@example.com").output().unwrap();
    assert!(o.status.success(), "{line}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Репозиторий со всем, что обычно ломается при копировании.
fn repo(root: &Path) -> PathBuf {
    let r = root.join("Проект 'лето'");
    fs::create_dir_all(r.join("src/пусто")).unwrap();
    fs::write(r.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(r.join("run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(r.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    sh(&r, "git init -q -b main . && git add -A && git commit -qm one && git branch side");
    fs::write(r.join("src/main.rs"), "fn main() { todo!() }\n").unwrap();
    sh(&r, "git stash -q");
    fs::write(r.join("src/new.rs"), "// не закоммичено\n").unwrap();
    fs::write(r.join(".env"), "A=1\n").unwrap();
    fs::set_permissions(r.join(".env"), fs::Permissions::from_mode(0o400)).unwrap();
    fs::write(r.join("-rf"), "x").unwrap();
    fs::write(r.join("@list"), "x").unwrap();
    fs::write(r.join("имя\nс переносом"), "x").unwrap();
    fs::write(r.join("a".repeat(180)), "x").unwrap();
    fs::write(r.join("big.bin"), (0..3_000_000u32).flat_map(|i| i.wrapping_mul(2654435761).to_le_bytes()).collect::<Vec<_>>()).unwrap();
    let hole = fs::File::create(r.join("hole.bin")).unwrap();
    hole.set_len(50_000_000).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&hole, b"end", 30_000_000).unwrap();
    symlink("src/main.rs", r.join("link")).unwrap();
    symlink("/нет/такого", r.join("broken")).unwrap();
    symlink("src", r.join("dirlink")).unwrap();
    fs::hard_link(r.join("big.bin"), r.join("twin.bin")).unwrap();
    sh(&r, "xattr -w user.note hello src/new.rs");
    r
}

fn away(p: &Packed) -> Away {
    Away { place: "test".into(), at: p.file.to_string_lossy().into(), id: None, sum: p.sum.clone(), plain: p.plain }
}

#[test]
fn many_pieces_open_as_one_archive() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("many");
    fs::create_dir(&r).unwrap();
    for i in 0..5u8 {
        let b: Vec<u8> = (0..5_000_003u32).map(|x| (x.wrapping_mul(2_654_435_761) >> 13) as u8 ^ i).collect();
        fs::write(r.join(format!("f{i}.bin")), b).unwrap();
    }
    let p = pack(&r, &look(&r).unwrap(), &d.path().join("tmp"), &|| false, |_, _, _| {}).unwrap();
    assert_eq!(safer_core::pack::sum(&p.file, &|| false).unwrap(), (p.sum.clone(), p.len));
    fs::create_dir(d.path().join("out")).unwrap();
    sh(d.path(), "/usr/bin/tar -xzf tmp/many.tar.gz -C out && diff -r many out/many && /usr/bin/gzip -t tmp/many.tar.gz");
    // Отмена посреди сжатия не оставляет ни файла, ни потоков.
    let n = std::cell::Cell::new(0);
    let stop = || { n.set(n.get() + 1); n.get() > 1 };
    assert_eq!(pack(&r, &look(&r).unwrap(), &d.path().join("tmp2"), &stop, |_, _, _| {}).err().unwrap().code, "cloud.cancelled");
    assert!(!d.path().join("tmp2/many.tar.gz").exists());
}

#[test]
fn repository_comes_back_the_same() {
    let d = tempfile::tempdir().unwrap();
    let r = repo(d.path());
    let _socket = std::os::unix::net::UnixListener::bind(d.path().join("s")).unwrap();
    fs::rename(d.path().join("s"), r.join("daemon.ipc")).unwrap();
    let before = look(&r).unwrap();
    assert!(ties(&r, &before).unwrap().is_empty());
    let steps = std::cell::RefCell::new(vec![]);
    let p = pack(&r, &before, &d.path().join("tmp"), &|| false, |s, n, all| steps.borrow_mut().push((s, n, all))).unwrap();
    assert_eq!(p.file.file_name().unwrap().to_str().unwrap(), "Проект 'лето'.tar.gz");
    assert_eq!(fs::metadata(&p.file).unwrap().mode() & 0o777, 0o600);
    assert!(p.len < before.size() && !p.plain);
    let steps = steps.into_inner();
    assert!(steps.iter().any(|s| s.0 == "pack") && steps.last().unwrap().0 == "check" && steps.iter().all(|s| s.1 <= s.2));
    assert_eq!(look(&r).unwrap(), before, "упаковка ничего не меняет");
    let status = sh(&r, "git status --porcelain && git stash list && git branch");

    // На прежнем месте что-то лежит: не трогаем.
    assert_eq!(unpack(&p.file, &r, &away(&p), &|| false, |_, _, _| {}).unwrap_err().code, "journal.taken");
    let old = d.path().join("old");
    fs::rename(&r, &old).unwrap();
    unpack(&p.file, &r, &away(&p), &|| false, |_, _, _| {}).unwrap();
    // Сравниваем до первой команды git: она обновит свой индекс.
    fs::remove_file(old.join("daemon.ipc")).unwrap();
    sh(d.path(), "diff -r --no-dereference old \"Проект 'лето'\"");
    assert_eq!(sh(&r, "git status --porcelain && git stash list && git branch"), status);
    sh(&r, "git fsck --strict");
    // Всё, кроме сокета: права, ссылки, время, признаки macOS.
    for (a, b) in [("run.sh", 0o755), (".env", 0o400)] {
        assert_eq!(fs::metadata(r.join(a)).unwrap().mode() & 0o777, b);
    }
    assert_eq!(fs::read_link(r.join("broken")).unwrap(), Path::new("/нет/такого"));
    assert_eq!(fs::read_link(r.join("dirlink")).unwrap(), Path::new("src"));
    assert!(r.join("src/пусто").is_dir() && !r.join("daemon.ipc").exists());
    assert_eq!(fs::metadata(r.join("big.bin")).unwrap().ino(), fs::metadata(r.join("twin.bin")).unwrap().ino());
    assert_eq!(sh(&r, "xattr -p user.note src/new.rs").trim(), "hello");
    let time = |p: &Path| { let m = fs::metadata(p.join("big.bin")).unwrap(); (m.mtime(), m.mtime_nsec()) };
    assert_eq!(time(&r), time(&old));
    let left: Vec<_> = fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 3, "временных папок не осталось: {left:?}");
}

#[test]
fn doubt_stops_everything() {
    let d = tempfile::tempdir().unwrap();
    let r = repo(d.path());
    let tmp = d.path().join("tmp");
    let l = look(&r).unwrap();
    let files = || fs::read_dir(&tmp).unwrap().count();
    // Отмена на упаковке и на сверке.
    for at in ["pack", "check"] {
        let stop = Cell::new(false);
        let e = pack(&r, &l, &tmp, &|| stop.get(), |s, _, _| stop.set(s == at));
        assert_eq!(e.err().unwrap().code, "cloud.cancelled");
        assert_eq!(files(), 0);
    }
    // Файл правят, пока он пакуется: и того же размера, и другого.
    for text in ["fn main() {;}", "другое"] {
        let once = Cell::new(false);
        let e = pack(&r, &look(&r).unwrap(), &tmp, &|| false, |s, _, _| {
            if s == "check" && !once.replace(true) {
                fs::write(r.join("src/new.rs"), text).unwrap();
                fs::write(r.join("big.bin"), text).unwrap();
            }
        });
        assert_eq!(e.err().unwrap().code, "cloud.changed");
        assert_eq!(files(), 0);
    }
    // Архив повредили или подменили в облаке.
    let l = look(&r).unwrap();
    let p = pack(&r, &l, &tmp, &|| false, |_, _, _| {}).unwrap();
    let to = d.path().join("other/Проект 'лето'");
    let mut b = fs::read(&p.file).unwrap();
    let mid = b.len() / 2;
    b[mid] ^= 1;
    let bad = d.path().join("bad.tar.gz");
    fs::write(&bad, b).unwrap();
    assert_eq!(unpack(&bad, &to, &away(&p), &|| false, |_, _, _| {}).unwrap_err().code, "cloud.other");
    assert!(!to.exists());
    // Отмена возврата: ни папки, ни мусора.
    let stop = Cell::new(false);
    let e = unpack(&p.file, &to, &away(&p), &|| stop.get(), |s, _, _| stop.set(s == "check"));
    assert_eq!(e.unwrap_err().code, "cloud.cancelled");
    assert_eq!(fs::read_dir(to.parent().unwrap()).unwrap().count(), 0);
}

#[test]
fn files_named_like_mac_metadata_survive() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("usb");
    fs::create_dir_all(&r).unwrap();
    fs::write(r.join("a.txt"), "a").unwrap();
    fs::write(r.join("._a.txt"), "не признаки, а файл").unwrap();
    let p = pack(&r, &look(&r).unwrap(), &d.path().join("tmp"), &|| false, |_, _, _| {}).unwrap();
    assert!(p.plain);
    fs::rename(&r, d.path().join("old")).unwrap();
    unpack(&p.file, &r, &away(&p), &|| false, |_, _, _| {}).unwrap();
    assert_eq!(fs::read_to_string(r.join("._a.txt")).unwrap(), "не признаки, а файл");
}

#[test]
fn linked_working_copies_stay_together() {
    let d = tempfile::tempdir().unwrap();
    let r = repo(d.path());
    let check = |p: &Path| ties(p, &look(p).unwrap()).unwrap();
    sh(&r, "git worktree add -q trees/in side");
    assert!(check(&r).is_empty());
    sh(&r, "git worktree add -q ../out -b out");
    assert_eq!(check(&r), ["cloud.has_trees"]);
    assert_eq!(check(&d.path().join("out")), ["cloud.worktree"]);
    assert!(git::worktree_admin(d.path().join("out").to_str().unwrap()).is_some());
    // Рабочую копию удалили, запись осталась: мешать нечему.
    fs::remove_dir_all(d.path().join("out")).unwrap();
    assert!(check(&r).is_empty());
}
