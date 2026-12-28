//! The native half of android.hardware.camera2.impl.CameraMetadataNative. A camera's static
//! description, every request and every result are these maps from tag to bytes; Java's
//! marshalers turn values into bytes and back. Vendor tags do not exist here.
use super::tags;
use crate::fw::os::pc;
use crate::heap::*;
use crate::vm::*;
use std::collections::BTreeMap;

#[derive(Default, Clone)]
struct Meta {
    /// tag -> bytes, in the layout of camera_metadata (native byte order)
    v: BTreeMap<i32, Vec<u8>>,
}

fn meta(p: i64) -> Option<&'static mut Meta> { if p == 0 { None } else { Some(unsafe { &mut *(p as usize as *mut Meta) }) } }
fn arr(vm: &mut Vm, b: &[u8]) -> Ref { vm.arr_bytes(b) }
fn tag(name: &str) -> i32 { tags::by_name(name).map_or(-1, |x| x.0) }
fn ty(t: i32) -> i32 { tags::type_of(t).unwrap_or(-1) }

pub fn register(n: &mut Nats) {
    n.class("Landroid/hardware/camera2/impl/CameraMetadataNative;");
    n.n("nativeAllocate", |_, _| Ok(crate::handle(Meta::default())));
    n.n("nativeAllocateCopy", |_, a| {
        let Some(m) = meta(a.j(0)) else { return Ok(0) };
        Ok(crate::handle(m.clone()))
    });
    n.n("nativeClose", |_, a| { let p = a.j(0); if p != 0 { unsafe { drop(Box::from_raw(p as usize as *mut Meta)) }; } Ok(0) });
    n.n("nativeSwap", |_, a| {
        if let (Some(x), Some(y)) = (meta(a.j(0)), meta(a.j(2))) { std::mem::swap(x, y); }
        Ok(0)
    });
    n.n("nativeIsEmpty", |_, a| Ok(meta(a.j(0)).map_or(true, |m| m.v.is_empty()) as u64));
    n.n("nativeGetEntryCount", |_, a| Ok(meta(a.j(0)).map_or(0, |m| m.v.len()) as u64));
    n.n("nativeSetupGlobalVendorTagDescriptor", |_, _| Ok(0));
    n.n("nativeGetTagFromKeyLocal", |vm, a| Ok(tag(&vm.str_get(a.r(2))) as u32 as u64));
    n.n("nativeGetTagFromKey", |vm, a| Ok(tag(&vm.str_get(a.r(0))) as u32 as u64));
    n.n("nativeGetTypeFromTagLocal", |_, a| Ok(ty(a.i(2)) as u32 as u64));
    n.n("nativeGetTypeFromTag", |_, a| Ok(ty(a.i(0)) as u32 as u64));
    n.n("nativeReadValues", |vm, a| {
        let (t, p) = (a.i(0), a.j(1));
        let Some(m) = meta(p) else { return Ok(0) };
        Ok(match m.v.get(&t) { Some(b) => arr(vm, b) as u64, None => 0 })
    });
    n.n("nativeWriteValues", |vm, a| {
        let (t, src, p) = (a.i(0), a.r(1), a.j(2));
        if t < 0 || ty(t) < 0 { return Ok(0); }
        let Some(m) = meta(p) else { return Ok(0) };
        if src == 0 {
            m.v.remove(&t);
        } else {
            let bytes = vm.cut(src, 0, vm.heap.len(src))?.to_vec();
            m.v.insert(t, bytes);
        }
        Ok(0)
    });
    n.n("nativeGetAllVendorKeys", |vm, _| {
        let c = vm.boot("Ljava/util/ArrayList;");
        super::super::os::mk(vm, c, "()V", &[])
    });
    n.n("nativeDump", |_, _| Ok(0));
    // a parcel that stays on this computer: the same as the values, tagged
    n.n("nativeWriteToParcel", |vm, a| {
        let Some(m) = meta(a.j(1)) else { return Ok(0) };
        let p = pc(vm.get_field(a.r(0), "mNativePtr") as i64);
        p.put(&(m.v.len() as i32).to_le_bytes());
        for (t, b) in &m.v {
            p.put(&t.to_le_bytes());
            p.put(&(b.len() as i32).to_le_bytes());
            p.put(b);
        }
        Ok(0)
    });
    n.n("nativeReadFromParcel", |vm, a| {
        let Some(m) = meta(a.j(1)) else { return Ok(0) };
        let p = pc(vm.get_field(a.r(0), "mNativePtr") as i64);
        m.v.clear();
        let mut pos = p.pos;
        let get4 = |p: &crate::fw::os::Parcel, at: &mut usize| -> Option<i32> {
            let e = at.checked_add(4)?;
            if e > p.d.len() { return None; }
            let v = i32::from_le_bytes(p.d[*at..e].try_into().ok()?);
            *at = e;
            Some(v)
        };
        let getb = |p: &crate::fw::os::Parcel, at: &mut usize, n: usize| -> Option<Vec<u8>> {
            let e = at.checked_add(n + 3 & !3)?;
            if e > p.d.len() { return None; }
            let v = p.d[*at..*at + n].to_vec();
            *at = e;
            Some(v)
        };
        let count = get4(p, &mut pos).unwrap_or(0).max(0).min(4096);
        for _ in 0..count {
            let Some(t) = get4(p, &mut pos) else { break };
            let n = get4(p, &mut pos).unwrap_or(-1);
            if n < 0 { break; }
            let Some(b) = getb(p, &mut pos, n as usize) else { break };
            m.v.insert(t, b);
        }
        p.pos = pos;
        Ok(0)
    });
}
