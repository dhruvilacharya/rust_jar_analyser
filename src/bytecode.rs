use crate::callgraph::MethodKey;
use crate::{Attribute, ClassFile, Constant, MethodInfo};
use std::collections::HashSet;
use std::io::{self, ErrorKind};

const INVOKEVIRTUAL: u8 = 0xB6;
const INVOKESPECIAL: u8 = 0xB7;
const INVOKESTATIC: u8 = 0xB8;
const INVOKEINTERFACE: u8 = 0xB9;
const INVOKEDYNAMIC: u8 = 0xBA;

/// Instruction lengths for opcodes 0x00-0xFF per JVMS Chapter 6.
/// 0 means variable-length instruction.
fn instruction_length(opcode: u8) -> u8 {
    match opcode {
        0x00 => 1, // nop
        0x01..=0x08 => 1,
        0x09..=0x0D => 2,
        0x0E..=0x11 => 1,
        0x12 => 2,
        0x13..=0x14 => 3,
        0x15..=0x19 => 2,
        0x1A..=0x35 => 1,
        0x36..=0x45 => 2,
        0x46..=0x59 => 1,
        0x5A..=0x5F => 1,
        0x60..=0x84 => 1,
        0x85 => 4,
        0x86..=0x88 => 1,
        0x89..=0x8A => 2,
        0x8B..=0x8E => 3,
        0x8F..=0x95 => 1,
        0x96..=0x99 => 3,
        0x9A..=0xA7 => 3,
        0xA8 => 5,
        0xA9 => 2,
        0xAA | 0xAB => 0, // tableswitch, lookupswitch
        0xAC..=0xB1 => 1,
        0xB2..=0xB5 => 3,
        0xB6..=0xB8 => 3,
        0xB9 => 5,
        0xBA => 5,
        0xBB => 3,
        0xBC..=0xBE => 2,
        0xBF => 1,
        0xC0..=0xC1 => 3,
        0xC2..=0xC3 => 1,
        0xC4 => 0, // wide
        0xC5 => 4,
        0xC6 => 3,
        0xC7 => 5,
        0xC8..=0xCA => 5,
        _ => 1,
    }
}

fn align4(offset: usize) -> usize {
    (offset + 3) & !3
}

fn next_instruction_offset(code: &[u8], offset: usize) -> io::Result<usize> {
    if offset >= code.len() {
        return Ok(offset);
    }

    let opcode = code[offset];
    let len = instruction_length(opcode);
    if len > 0 {
        let next = offset + len as usize;
        if next > code.len() {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("truncated instruction at offset {offset}"),
            ));
        }
        return Ok(next);
    }

    match opcode {
        0xAA => {
            // tableswitch
            let base = align4(offset + 1);
            if base + 12 > code.len() {
                return Err(io::Error::new(ErrorKind::InvalidData, "truncated tableswitch"));
            }
            let low = i32::from_be_bytes(code[base + 4..base + 8].try_into().unwrap()) as isize;
            let high = i32::from_be_bytes(code[base + 8..base + 12].try_into().unwrap()) as isize;
            let jump_count = (high - low + 1).max(0) as usize;
            let end = base + 12 + jump_count * 4;
            if end > code.len() {
                return Err(io::Error::new(ErrorKind::InvalidData, "truncated tableswitch jumps"));
            }
            Ok(end)
        }
        0xAB => {
            // lookupswitch
            let base = align4(offset + 1);
            if base + 8 > code.len() {
                return Err(io::Error::new(ErrorKind::InvalidData, "truncated lookupswitch"));
            }
            let npairs = i32::from_be_bytes(code[base + 4..base + 8].try_into().unwrap()) as usize;
            let end = base + 8 + npairs * 8;
            if end > code.len() {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "truncated lookupswitch pairs",
                ));
            }
            Ok(end)
        }
        0xC4 => {
            if offset + 4 > code.len() {
                return Err(io::Error::new(ErrorKind::InvalidData, "truncated wide"));
            }
            let wide_opcode = code[offset + 1];
            let wide_len = match wide_opcode {
                0x84 => 6,
                0x15..=0x19 | 0x36..=0x3A => 4,
                _ => {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        format!("unsupported wide opcode: {wide_opcode}"),
                    ));
                }
            };
            Ok(offset + wide_len)
        }
        _ => Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("unknown variable-length opcode: {opcode:#04x}"),
        )),
    }
}

fn read_u16(code: &[u8], offset: usize) -> io::Result<u16> {
    if offset + 2 > code.len() {
        return Err(io::Error::new(ErrorKind::InvalidData, "truncated u16 operand"));
    }
    Ok(u16::from_be_bytes(code[offset..offset + 2].try_into().unwrap()))
}

fn resolve_invoke_index(class: &ClassFile, index: u16) -> io::Result<MethodKey> {
    class.resolve_method_ref(index)
}

fn resolve_invokedynamic(class: &ClassFile, index: u16) -> io::Result<MethodKey> {
    match &class.constant_pool[index as usize - 1] {
        Constant::InvokeDynamic {
            name_and_type_index,
            ..
        } => class.resolve_name_and_type(*name_and_type_index, class.class_internal_name()?),
        other => Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("expected InvokeDynamic, got {other:?}"),
        )),
    }
}

fn append_constant_pool_value(fp: &mut Vec<u8>, class: &ClassFile, index: u16) {
    fp.push(b'|');
    match &class.constant_pool[index as usize - 1] {
        Constant::Utf8(s) => fp.extend_from_slice(s.as_bytes()),
        Constant::String { string_index } => {
            if let Ok(s) = class.get_constant_utf8(*string_index) {
                fp.extend_from_slice(s.as_bytes());
            }
        }
        Constant::Integer(v) => fp.extend_from_slice(v.to_string().as_bytes()),
        Constant::Float(v) => fp.extend_from_slice(v.to_string().as_bytes()),
        Constant::ClassInfo { name_index } => {
            if let Ok(s) = class.get_constant_utf8(*name_index) {
                fp.extend_from_slice(s.as_bytes());
            }
        }
        Constant::NameAndType {
            name_index,
            descriptor_index,
        } => {
            if let (Ok(name), Ok(desc)) = (
                class.get_constant_utf8(*name_index),
                class.get_constant_utf8(*descriptor_index),
            ) {
                fp.extend_from_slice(name.as_bytes());
                fp.push(b':');
                fp.extend_from_slice(desc.as_bytes());
            }
        }
        _ => {}
    }
}

pub(crate) fn method_body_fingerprint(class: &ClassFile, method: &MethodInfo) -> Option<Vec<u8>> {
    let code = method
        .attributes
        .iter()
        .find_map(|attr| match attr {
            Attribute::Code { code, .. } => Some(code.as_slice()),
            _ => None,
        })?;

    let mut fp = code.to_vec();
    let mut offset = 0;

    while offset < code.len() {
        let opcode = code[offset];
        match opcode {
            0x12 => {
                append_constant_pool_value(&mut fp, class, code[offset + 1] as u16);
                offset += 2;
                continue;
            }
            0x13 => {
                if let Ok(index) = read_u16(code, offset + 1) {
                    append_constant_pool_value(&mut fp, class, index);
                }
                offset += 3;
                continue;
            }
            INVOKEVIRTUAL | INVOKESPECIAL | INVOKESTATIC | INVOKEINTERFACE => {
                if let Ok(index) = read_u16(code, offset + 1) {
                    if let Ok(key) = resolve_invoke_index(class, index) {
                        fp.extend_from_slice(b"|M|");
                        fp.extend_from_slice(key.display_signature().as_bytes());
                    }
                }
            }
            INVOKEDYNAMIC => {
                if let Ok(index) = read_u16(code, offset + 1) {
                    if let Ok(key) = resolve_invokedynamic(class, index) {
                        fp.extend_from_slice(b"|M|");
                        fp.extend_from_slice(key.display_signature().as_bytes());
                    }
                }
            }
            _ => {}
        }
        offset = next_instruction_offset(code, offset).unwrap_or(code.len());
    }

    Some(fp)
}

pub fn extract_invoked_methods(class: &ClassFile, code: &[u8]) -> io::Result<Vec<MethodKey>> {
    let mut seen = HashSet::new();
    let mut methods = Vec::new();
    let mut offset = 0;

    while offset < code.len() {
        let opcode = code[offset];
        match opcode {
            INVOKEVIRTUAL | INVOKESPECIAL | INVOKESTATIC | INVOKEINTERFACE => {
                let index = read_u16(code, offset + 1)?;
                let key = resolve_invoke_index(class, index)?;
                if seen.insert(key.clone()) {
                    methods.push(key);
                }
            }
            INVOKEDYNAMIC => {
                let index = read_u16(code, offset + 1)?;
                let key = resolve_invokedynamic(class, index)?;
                if seen.insert(key.clone()) {
                    methods.push(key);
                }
            }
            _ => {}
        }
        offset = next_instruction_offset(code, offset)?;
    }

    Ok(methods)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_class;
    use std::fs::File;

    #[test]
    fn test_extract_invoked_methods_from_fixture() -> io::Result<()> {
        let f = File::open("testdata/deadcode/deadcode/App.class")?;
        let class = read_class(f)?;
        let main = class
            .method_info
            .iter()
            .find(|m| class.get_constant_utf8(m.name_index).ok() == Some("main"))
            .unwrap();
        let code = main
            .attributes
            .iter()
            .find_map(|a| match a {
                crate::Attribute::Code { code, .. } => Some(code.as_slice()),
                _ => None,
            })
            .unwrap();
        let invoked = extract_invoked_methods(&class, code)?;
        assert!(invoked.iter().any(|m| m.name == "used"));
        Ok(())
    }
}
