#![no_std]

#[no_mangle]
pub extern "C" fn probe(x: u64) -> u64 {
    x.wrapping_add(1)
}
