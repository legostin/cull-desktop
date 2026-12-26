//! Виды содержимого: по расширению файла и по роли папки.
use crate::tree::*;
use serde::Serialize;

/// Виды отдельных файлов. Порядок хранится в снимке, менять его нельзя.
pub const KINDS: usize = 16;
pub const FILE_KINDS: [&str; KINDS] = [
    "other", "image", "video", "audio", "document", "archive", "code", "binary", "disk_image",
    "ai_model", "database", "log", "design", "data", "three_d", "font",
];

/// Вид файла по имени. Вызывается миллионы раз, поэтому без выделения памяти.
pub fn of(name: &str) -> u8 {
    let Some(dot) = name.rfind('.') else { return 0 };
    let ext = &name.as_bytes()[dot + 1..];
    if ext.is_empty() || ext.len() > 11 {
        return 0;
    }
    let mut low = [0u8; 11];
    for (o, c) in low.iter_mut().zip(ext) {
        *o = c.to_ascii_lowercase();
    }
    match &low[..ext.len()] {
        b"jpg" | b"jpeg" | b"png" | b"gif" | b"heic" | b"heif" | b"webp" | b"tif" | b"tiff"
        | b"bmp" | b"raw" | b"cr2" | b"cr3" | b"nef" | b"arw" | b"dng" | b"avif" | b"ico"
        | b"icns" | b"svg" => 1,
        b"mp4" | b"mov" | b"mkv" | b"avi" | b"webm" | b"m4v" | b"mpg" | b"mpeg" | b"mts"
        | b"m2ts" | b"wmv" | b"flv" | b"braw" | b"r3d" => 2,
        b"mp3" | b"wav" | b"flac" | b"aac" | b"m4a" | b"aif" | b"aiff" | b"ogg" | b"opus"
        | b"caf" | b"mid" | b"m4b" => 3,
        b"pdf" | b"doc" | b"docx" | b"xls" | b"xlsx" | b"ppt" | b"pptx" | b"pages" | b"numbers"
        | b"key" | b"txt" | b"md" | b"rtf" | b"epub" | b"odt" | b"ods" | b"tex" | b"djvu"
        | b"fb2" | b"mobi" => 4,
        b"zip" | b"gz" | b"tgz" | b"bz2" | b"xz" | b"zst" | b"7z" | b"rar" | b"tar" | b"jar"
        | b"war" | b"whl" | b"crate" | b"xip" | b"pkg" | b"apk" | b"aab" | b"ipa" | b"asar" => 5,
        b"rs" | b"js" | b"mjs" | b"cjs" | b"ts" | b"tsx" | b"jsx" | b"py" | b"go" | b"c" | b"h"
        | b"cc" | b"cpp" | b"hpp" | b"m" | b"mm" | b"swift" | b"kt" | b"java" | b"rb" | b"php"
        | b"cs" | b"scala" | b"lua" | b"sh" | b"html" | b"css" | b"scss" | b"vue" | b"svelte"
        | b"sql" | b"toml" | b"yml" | b"yaml" | b"map" | b"dart" | b"ex" | b"hs" | b"zig" | b"gd"
        | b"ipynb" => 6,
        b"dylib" | b"so" | b"a" | b"o" | b"rlib" | b"rmeta" | b"dll" | b"exe" | b"node" | b"wasm"
        | b"bin" | b"class" | b"pyc" | b"framework" | b"car" | b"pak" | b"lib" | b"pdb" => 7,
        b"dmg" | b"iso" | b"img" | b"vmdk" | b"qcow2" | b"vdi" | b"vhd" | b"vhdx" | b"sparseimage"
        | b"hdd" | b"ipsw" => 8,
        b"gguf" | b"safetensors" | b"ggml" | b"pt" | b"pth" | b"ckpt" | b"onnx" | b"mlmodel"
        | b"tflite" | b"h5" | b"keras" => 9,
        b"db" | b"sqlite" | b"sqlite3" | b"sqlite-wal" | b"db-wal" | b"ldb" | b"mdb" | b"realm"
        | b"wt" | b"ibd" | b"storedata" => 10,
        b"log" | b"ips" | b"crash" | b"tracev3" | b"diag" | b"spin" => 11,
        b"psd" | b"psb" | b"ai" | b"sketch" | b"fig" | b"xd" | b"indd" | b"afphoto"
        | b"afdesign" | b"procreate" | b"aep" | b"prproj" => 12,
        b"json" | b"jsonl" | b"csv" | b"tsv" | b"parquet" | b"xml" | b"plist" | b"npy" | b"npz"
        | b"arrow" | b"avro" | b"ndjson" | b"har" => 13,
        b"blend" | b"fbx" | b"obj" | b"glb" | b"gltf" | b"stl" | b"usdz" | b"usd" | b"3mf"
        | b"step" | b"uasset" | b"pck" | b"dae" | b"ply" => 14,
        b"ttf" | b"otf" | b"ttc" | b"woff" | b"woff2" => 15,
        _ => 0,
    }
}

/// Доли от суммы, 255 — всё.
pub fn pack(mix: &[u64; KINDS]) -> [u8; KINDS] {
    let total: u64 = mix.iter().sum();
    let mut out = [0; KINDS];
    if total > 0 {
        for (o, m) in out.iter_mut().zip(mix) {
            *o = (*m as f64 / total as f64 * 255.0).round() as u8;
        }
    }
    out
}

/// Роль папки важнее расширений: node_modules — это зависимости, а не код.
pub fn role(name: &str, own: u16, parent: u16) -> Option<&'static str> {
    if own & F_DIR == 0 {
        return None;
    }
    if own & F_PYVENV != 0 {
        return Some("deps");
    }
    Some(match name {
        ".git" => "git",
        "node_modules" | "Pods" | "site-packages" | ".pnpm-store" => "deps",
        "target" if parent & F_CARGO != 0 || own & F_CACHETAG != 0 => "build",
        ".next" | ".nuxt" | ".turbo" | ".svelte-kit" | ".parcel-cache" | "__pycache__"
        | "DerivedData" => "build",
        "build" | "dist" | "out" if parent & (F_PKGJSON | F_GRADLE | F_CARGO) != 0 => "build",
        ".gradle" if parent & F_GRADLE != 0 => "build",
        "Caches" | ".cache" | "_cacache" | "Cache" | "Code Cache" | "GPUCache" => "cache",
        _ if name.ends_with(".app") => "app",
        _ if name.ends_with(".photoslibrary") => "image",
        _ => return None,
    })
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Share {
    pub kind: &'static str,
    pub size: u64,
}

/// Из чего состоит папка.
pub fn breakdown(t: &Tree, id: u32) -> Vec<Share> {
    let mut files = [0u64; KINDS];
    let mut roles: std::collections::HashMap<&'static str, u64> = Default::default();
    let mut stack = vec![id];
    while let Some(i) = stack.pop() {
        let n = &t.nodes[i as usize];
        if !n.is_dir() {
            files[n.mix[0] as usize % KINDS] += n.size;
            continue;
        }
        let parts: u64 = n.mix.iter().map(|&m| m as u64).sum();
        if parts == 0 {
            files[0] += n.own;
        } else {
            for (f, m) in files.iter_mut().zip(n.mix) {
                *f += (n.own as u128 * m as u128 / parts as u128) as u64;
            }
        }
        for c in t.children(i) {
            let k = &t.nodes[c as usize];
            match role(t.name(c), k.flags, n.flags) {
                Some(r) => *roles.entry(r).or_default() += k.size,
                None => stack.push(c),
            }
        }
    }
    for (k, s) in FILE_KINDS.iter().zip(files) {
        *roles.entry(k).or_default() += s;
    }
    let mut v: Vec<Share> =
        roles.into_iter().filter(|r| r.1 > 0).map(|(kind, size)| Share { kind, size }).collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.size));
    v
}

#[derive(Serialize, Debug, Clone)]
pub struct Repo {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub git: u64,
    pub deps: u64,
    pub build: u64,
    pub mtime: u32,
    pub worktree: bool,
    /// Технологии по файлам в корне.
    pub stack: Vec<&'static str>,
}

/// Папка — корень репозитория или рабочего дерева.
pub fn is_repo(t: &Tree, id: u32) -> bool {
    let n = &t.nodes[id as usize];
    n.is_dir() && (n.has(F_GITFILE) || t.child(id, ".git").is_some())
}

pub fn repos(t: &Tree, home: &str) -> Vec<Repo> {
    let Some(h) = t.find(home) else { return vec![] };
    let mut out = Vec::new();
    // Второе поле — номер внешнего репозитория в списке: вложенный показываем отдельно.
    let mut stack: Vec<(u32, Option<usize>)> =
        t.children(h).filter(|&c| !matches!(t.name(c), "Library" | ".Trash")).map(|c| (c, None)).collect();
    while let Some((i, mut owner)) = stack.pop() {
        let n = &t.nodes[i as usize];
        if !n.is_dir() {
            continue;
        }
        if is_repo(t, i) {
            let mut tech = Vec::new();
            for (f, s) in [
                (F_PKGJSON, "JavaScript"),
                (F_CARGO, "Rust"),
                (F_PODFILE, "iOS"),
                (F_GRADLE, "Gradle"),
            ] {
                if n.has(f) {
                    tech.push(s);
                }
            }
            out.push(Repo {
                path: t.path(i),
                name: t.name(i).into(),
                size: n.size,
                git: 0,
                deps: 0,
                build: 0,
                mtime: n.mtime,
                worktree: n.has(F_GITFILE),
                stack: tech,
            });
            owner = Some(out.len() - 1);
        }
        for c in t.children(i) {
            let k = &t.nodes[c as usize];
            match role(t.name(c), k.flags, n.flags) {
                Some(r) => {
                    if let Some(o) = owner {
                        match r {
                            "git" => out[o].git += k.size,
                            "deps" => out[o].deps += k.size,
                            "build" | "cache" => out[o].build += k.size,
                            _ => {}
                        }
                    }
                }
                None => stack.push((c, owner)),
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.size));
    out
}
