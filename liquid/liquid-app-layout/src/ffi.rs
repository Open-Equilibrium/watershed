use crate::tree::{Available, FIELDS, LayoutTree, Measured};
use serde_json::Value;
use std::panic::{AssertUnwindSafe, catch_unwind};

pub type MeasureFn = extern "C" fn(u32, f32, f32, f32, f32, *mut f32);

const NONE: f32 = -1.0;
const MIN_CONTENT: f32 = -2.0;
const MAX_CONTENT: f32 = -3.0;

fn read(json: *const u8, len: usize) -> Option<Value> {
    if json.is_null() {
        return None;
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(json, len) }).ok()
}

fn guarded<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(fallback)
}

fn space(value: f32) -> Available {
    match value {
        MIN_CONTENT => Available::MinContent,
        value if value < 0.0 => Available::MaxContent,
        value => Available::Definite(value),
    }
}

fn code(space: Available) -> f32 {
    match space {
        Available::Definite(px) => px.max(0.0),
        Available::MinContent => MIN_CONTENT,
        Available::MaxContent => MAX_CONTENT,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_new(json: *const u8, len: usize) -> *mut LayoutTree {
    guarded(std::ptr::null_mut(), || {
        let tree = read(json, len).and_then(|nodes| LayoutTree::new(&nodes));
        tree.map_or(std::ptr::null_mut(), |tree| Box::into_raw(Box::new(tree)))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_style(
    tree: *mut LayoutTree,
    node: u32,
    json: *const u8,
    len: usize,
) -> bool {
    guarded(false, || {
        let tree = unsafe { tree.as_mut() };
        let style = read(json, len);
        tree.zip(style)
            .and_then(|(tree, style)| tree.set_style(node as usize, &style))
            .is_some()
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_dirty(tree: *mut LayoutTree, node: u32) {
    if let Some(tree) = unsafe { tree.as_mut() } {
        tree.mark_dirty(node as usize);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_compute(
    tree: *mut LayoutTree,
    root: u32,
    width: f32,
    height: f32,
    measure: MeasureFn,
    out: *mut f32,
    out_len: usize,
) -> bool {
    guarded(false, || {
        let Some(tree) = (unsafe { tree.as_mut() }) else {
            return false;
        };
        if out.is_null() || out_len < tree.len() * FIELDS || root as usize >= tree.len() {
            return false;
        }
        let mut ask = |node: usize, known: [Option<f32>; 2], available: [Available; 2]| {
            let mut answer = [0.0_f32, 0.0, NONE];
            let known = known.map(|known| known.unwrap_or(NONE));
            let available = available.map(code);
            let slot = answer.as_mut_ptr();
            measure(
                node as u32,
                known[0],
                known[1],
                available[0],
                available[1],
                slot,
            );
            Measured {
                width: answer[0],
                height: answer[1],
                baseline: (answer[2] >= 0.0).then_some(answer[2]),
            }
        };
        tree.compute(root as usize, [space(width), space(height)], &mut ask);
        tree.write(unsafe { std::slice::from_raw_parts_mut(out, out_len) });
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn liquid_app_layout_free(tree: *mut LayoutTree) {
    if !tree.is_null() {
        drop(unsafe { Box::from_raw(tree) });
    }
}
