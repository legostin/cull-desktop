//! Контрольные суммы из системной библиотеки.
use std::ffi::c_void;
#[repr(C, align(16))]
struct Ctx([u8; 256]);
unsafe extern "C" {
    fn CC_SHA256_Init(c: *mut Ctx) -> i32;
    fn CC_SHA256_Update(c: *mut Ctx, d: *const c_void, n: u32) -> i32;
    fn CC_SHA256_Final(o: *mut u8, c: *mut Ctx) -> i32;
    fn CC_MD5_Init(c: *mut Ctx) -> i32;
    fn CC_MD5_Update(c: *mut Ctx, d: *const c_void, n: u32) -> i32;
    fn CC_MD5_Final(o: *mut u8, c: *mut Ctx) -> i32;
}
/// SHA-256 и MD5 сразу: первой у Google иногда ещё нет.
pub struct Sums(Box<Ctx>, Box<Ctx>);
impl Sums {
    pub fn new() -> Sums {
        let mut s = Sums(Box::new(Ctx([0; 256])), Box::new(Ctx([0; 256])));
        unsafe {
            CC_SHA256_Init(&mut *s.0);
            CC_MD5_Init(&mut *s.1);
        }
        s
    }
    pub fn add(&mut self, b: &[u8]) {
        for b in b.chunks(1 << 30) {
            unsafe {
                CC_SHA256_Update(&mut *self.0, b.as_ptr().cast(), b.len() as u32);
                CC_MD5_Update(&mut *self.1, b.as_ptr().cast(), b.len() as u32);
            }
        }
    }
    pub fn end(mut self) -> ([u8; 32], [u8; 16]) {
        let (mut a, mut b) = ([0; 32], [0; 16]);
        unsafe {
            CC_SHA256_Final(a.as_mut_ptr(), &mut *self.0);
            CC_MD5_Final(b.as_mut_ptr(), &mut *self.1);
        }
        (a, b)
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Отпечаток списка: одинаковый список даёт одну и ту же строку.
pub fn mark(v: impl IntoIterator<Item = impl std::fmt::Debug>) -> String {
    let mut s = Sums::new();
    v.into_iter().for_each(|x| s.add(format!("{x:?}\n").as_bytes()));
    hex(&s.end().0)
}
