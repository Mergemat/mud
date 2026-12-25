//! Vulkan interface adjustments for Naga 31. Keep these isolated from WGSL.
//! Remove when upstream emits these Vulkan interfaces directly.
use spirv::{BuiltIn, Decoration, Op, StorageClass};
use std::collections::{HashMap, HashSet};

// Only called with a freshly produced Naga module, never external bytecode.
fn instructions(words: &[u32]) -> impl Iterator<Item = (Op, &[u32])> {
    let mut body = &words[5..];
    std::iter::from_fn(move || {
        let header = *body.first()?;
        let count = (header >> 16) as usize;
        assert!(
            count > 0,
            "invalid zero-length SPIR-V instruction from Naga"
        );
        let (instruction, rest) = body.split_at(count);
        body = rest;
        Some((
            Op::from_u32(header & 0xffff).expect("Naga SPIR-V opcode"),
            instruction,
        ))
    })
}

pub fn interface(words: Vec<u32>) -> super::Result<Vec<u32>> {
    let mut members = HashMap::new();
    let mut shared = HashSet::new();
    let mut buffers = HashSet::new();
    let mut masks = HashMap::new();
    let mut uint = 0;
    for (op, inst) in instructions(&words) {
        match op {
            Op::TypeInt if inst[2..] == [32, 0] => uint = inst[1],
            Op::TypeArray | Op::TypeRuntimeArray => {
                members.insert(inst[1], &inst[2..3]);
            }
            Op::TypeStruct => {
                members.insert(inst[1], &inst[2..]);
            }
            Op::TypePointer => match StorageClass::from_u32(inst[2]) {
                Some(StorageClass::Workgroup) => {
                    shared.insert(inst[3]);
                }
                Some(
                    StorageClass::Uniform
                    | StorageClass::StorageBuffer
                    | StorageClass::PushConstant,
                ) => {
                    buffers.insert(inst[3]);
                }
                _ => {}
            },
            Op::Decorate
                if inst[2..] == [Decoration::BuiltIn as u32, BuiltIn::SampleMask as u32] =>
            {
                masks.insert(inst[1], 0);
            }
            _ => {}
        }
    }
    if shared.is_empty() && masks.is_empty() {
        return Ok(words);
    }

    // VUID-StandaloneSpirv-None-10684. Workgroup memory cannot carry
    // buffer layout annotations. Never strip layout used by a host buffer.
    for types in [&mut shared, &mut buffers] {
        let mut todo = types.iter().copied().collect::<Vec<_>>();
        while let Some(id) = todo.pop() {
            if let Some(children) = members.get(&id) {
                todo.extend(children.iter().copied().filter(|ty| types.insert(*ty)));
            }
        }
    }
    let mut out = words[..5].to_vec();
    let mut bound = words[3];
    let mut new_id = || {
        let id = bound;
        bound += 1;
        id
    };
    let mut array = 0;
    let mut zero = 0;
    for (op, inst) in instructions(&words) {
        if matches!(op, Op::MemberDecorate | Op::Decorate) && shared.contains(&inst[1]) {
            let decoration = inst[if op == Op::MemberDecorate { 3 } else { 2 }];
            if matches!(
                Decoration::from_u32(decoration),
                Some(
                    Decoration::ArrayStride
                        | Decoration::Offset
                        | Decoration::MatrixStride
                        | Decoration::ColMajor
                        | Decoration::RowMajor
                )
            ) {
                if buffers.contains(&inst[1]) {
                    return Err(
                        "Vulkan requires distinct aggregate types for workgroup and host memory"
                            .into(),
                    );
                }
                continue;
            }
        }

        // VUID-SampleMask-SampleMask-04359. WGSL exposes a scalar, Vulkan
        // requires a one-word array. Point the original loads/stores at [0].
        if op == Op::Variable && masks.contains_key(&inst[2]) {
            if array == 0 {
                zero = new_id();
                let one = new_id();
                array = new_id();
                out.extend([4 << 16 | Op::Constant as u32, uint, zero, 0]);
                out.extend([4 << 16 | Op::Constant as u32, uint, one, 1]);
                out.extend([4 << 16 | Op::TypeArray as u32, array, uint, one]);
            }
            let ptr = new_id();
            masks.insert(inst[2], inst[1]);
            out.extend([4 << 16 | Op::TypePointer as u32, ptr, inst[3], array]);
            out.extend([inst[0], ptr, inst[2], inst[3]]);
            continue;
        }
        if matches!(op, Op::Load | Op::Store) {
            let operand = if op == Op::Load { 3 } else { 1 };
            if let Some(&ptr) = masks.get(&inst[operand]) {
                let element = new_id();
                out.extend([
                    5 << 16 | Op::AccessChain as u32,
                    ptr,
                    element,
                    inst[operand],
                    zero,
                ]);
                let offset = out.len();
                out.extend(inst);
                out[offset + operand] = element;
                continue;
            }
        }
        out.extend(inst);
    }
    out[3] = bound;
    Ok(out)
}
