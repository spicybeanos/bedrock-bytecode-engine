use std::collections::HashMap;
use crate::vm::{InstrParam, Instruction};

/*
Structure of the bytecode (all integers are little-endian):
- 4 bytes: format version (i32)
- 8 bytes: number of label entries (u64)
- label entries: for each label, 8-byte hash (u64) followed by the 8-byte
  byte offset (u64) of the target instruction within the instruction stream
- 8 bytes: length of the instruction stream (u64, excluding this field)
- instruction stream:
  - 1 byte: instruction opcode
  - N bytes: parameter descriptors (from Instruction::param_opcode())
  - parameter data, encoded according to the descriptors
*/
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssembleError {
    InvalidLabelIndex,
}

pub fn assemble(
    instrs: Vec<Instruction>,
    label_indexs: HashMap<u64, usize>,
    version: i32
) -> Result<Vec<u8>, AssembleError> {
    // Encode instructions first and record the new byte offset of every old
    // instruction index in the assembled instruction stream.
    let mut instruction_bytes: Vec<u8> = Vec::new();
    let mut instr_index_to_bytecode_index_map: Vec<u64> = Vec::with_capacity(instrs.len());
    for instr in &instrs {
        instr_index_to_bytecode_index_map.push(instruction_bytes.len() as u64);
        encode_instruction(&mut instruction_bytes, instr);
    }

    // Remap each label hash from its old instruction index to the new byte
    // offset in the assembled instruction stream.
    let mut new_label_indexs: HashMap<u64, u64> = HashMap::new();
    for (hash, old_index) in &label_indexs {
        let new_offset = instr_index_to_bytecode_index_map
            .get(*old_index)
            .copied()
            .ok_or(AssembleError::InvalidLabelIndex)?;
        new_label_indexs.insert(*hash, new_offset);
    }

    // Sort labels so identical inputs always produce identical bytecode.
    let mut labels: Vec<(u64, u64)> = new_label_indexs.into_iter().collect();
    labels.sort_unstable_by_key(|(hash, _)| *hash);

    let mut bytecode: Vec<u8> = Vec::new();
    bytecode.extend_from_slice(&version.to_le_bytes());
    bytecode.extend_from_slice(&(labels.len() as u64).to_le_bytes());
    for (hash, offset) in labels {
        bytecode.extend_from_slice(&hash.to_le_bytes());
        bytecode.extend_from_slice(&offset.to_le_bytes());
    }
    bytecode.extend_from_slice(&(instruction_bytes.len() as u64).to_le_bytes());
    bytecode.extend_from_slice(&instruction_bytes);

    Ok(bytecode)
}

fn encode_instruction(instr_bytes: &mut Vec<u8>, curr_instr: &Instruction) {
    instr_bytes.push(curr_instr.to_opcode());
    instr_bytes.extend_from_slice(&curr_instr.param_opcode());

    match curr_instr {
        Instruction::Pass | Instruction::Ret | Instruction::Halt => {}

        // (dest register, parameter, parameter)
        Instruction::Read(r, p1, p2)
        | Instruction::Write(r, p1, p2)
        | Instruction::Check(r, p1, p2)
        | Instruction::ReadW(r, p1, p2)
        | Instruction::WriteW(r, p1, p2)
        | Instruction::Pcheck(r, p1, p2)
        | Instruction::Pread(r, p1, p2)
        | Instruction::Pwrite(r, p1, p2)
        | Instruction::PreadW(r, p1, p2)
        | Instruction::PwriteW(r, p1, p2)
        | Instruction::Eq(r, p1, p2)
        | Instruction::Neq(r, p1, p2)
        | Instruction::Lt(r, p1, p2)
        | Instruction::Gt(r, p1, p2)
        | Instruction::Lte(r, p1, p2)
        | Instruction::Gte(r, p1, p2)
        | Instruction::And(r, p1, p2)
        | Instruction::Or(r, p1, p2)
        | Instruction::Xor(r, p1, p2)
        | Instruction::Feq(r, p1, p2)
        | Instruction::Fneq(r, p1, p2)
        | Instruction::Flt(r, p1, p2)
        | Instruction::Fgt(r, p1, p2)
        | Instruction::Flte(r, p1, p2)
        | Instruction::Fgte(r, p1, p2) => {
            instr_bytes.push(*r);
            write_param(instr_bytes, p1);
            write_param(instr_bytes, p2);
        }

        // (dest register, parameter)
        Instruction::Alloc(r, p)
        | Instruction::Realloc(r, p)
        | Instruction::Vlen(r, p)
        | Instruction::Palloc(r, p)
        | Instruction::Prealloc(r, p)
        | Instruction::Pvlen(r, p)
        | Instruction::Powner(r, p)
        | Instruction::Add(r, p)
        | Instruction::Sub(r, p)
        | Instruction::Mult(r, p)
        | Instruction::Div(r, p)
        | Instruction::Mod(r, p)
        | Instruction::Lshift(r, p)
        | Instruction::Rshift(r, p)
        | Instruction::Sqrt(r, p)
        | Instruction::Fadd(r, p)
        | Instruction::Fsub(r, p)
        | Instruction::Fmult(r, p)
        | Instruction::Fdiv(r, p)
        | Instruction::Fmod(r, p)
        | Instruction::Fsqrt(r, p)
        | Instruction::Finv(r, p)
        | Instruction::Not(r, p)
        | Instruction::Mov(r, p) => {
            instr_bytes.push(*r);
            write_param(instr_bytes, p);
        }

        // (parameter)
        Instruction::Free(p) | Instruction::Pfree(p) | Instruction::Push(p) => {
            write_param(instr_bytes, p);
        }

        // (u64 target)
        Instruction::Jmp(target) | Instruction::Call(target) => {
            instr_bytes.extend_from_slice(&target.to_le_bytes());
        }

        // (condition register, u64 target)
        Instruction::Jif(r, target) | Instruction::Jnif(r, target) => {
            instr_bytes.push(*r);
            instr_bytes.extend_from_slice(&target.to_le_bytes());
        }

        // (u64, u64)
        Instruction::Ecall(first, second) => {
            instr_bytes.extend_from_slice(&first.to_le_bytes());
            instr_bytes.extend_from_slice(&second.to_le_bytes());
        }

        // (pop destination register)
        Instruction::Pop(r) => {
            instr_bytes.push(*r);
        }

        // (register, register)
        Instruction::Itof(r1, r2) | Instruction::Ftoi(r1, r2) => {
            instr_bytes.push(*r1);
            instr_bytes.push(*r2);
        }

        // (u64 hash, parameter, parameter)
        Instruction::SyscallH(hash, p1, p2) | Instruction::Syscall1(hash, p1, p2) => {
            instr_bytes.extend_from_slice(&hash.to_le_bytes());
            write_param(instr_bytes, p1);
            write_param(instr_bytes, p2);
        }

        // (register, u64 hash)
        Instruction::Import(r, hash) => {
            instr_bytes.push(*r);
            instr_bytes.extend_from_slice(&hash.to_le_bytes());
        }

        // (u64 code, parameter)
        Instruction::Panic(code, p) => {
            instr_bytes.extend_from_slice(&code.to_le_bytes());
            write_param(instr_bytes, p);
        }

        // (register, u64 code, parameter)
        Instruction::Assert(r, code, p) => {
            instr_bytes.push(*r);
            instr_bytes.extend_from_slice(&code.to_le_bytes());
            write_param(instr_bytes, p);
        }
    }
}

fn write_param(instr_bytes: &mut Vec<u8>, param: &InstrParam) {
    match param {
        InstrParam::Register(r) => instr_bytes.push(*r),
        InstrParam::Value(v) => instr_bytes.extend_from_slice(&v.to_le_bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_u64(bytes: &[u8], offset: usize) -> u64 {
        u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
    }

    #[test]
    fn assembles_empty_program() {
        let bytes = assemble(Vec::new(), HashMap::new(), 7).expect("assembly should succeed");

        assert_eq!(&bytes[0..4], &7i32.to_le_bytes());
        assert_eq!(read_u64(&bytes, 4), 0); // label count
        assert_eq!(read_u64(&bytes, 12), 0); // instruction stream length
        assert_eq!(bytes.len(), 20);
    }

    #[test]
    fn remaps_labels_from_instruction_indices_to_byte_offsets() {
        let instrs = vec![
            Instruction::Pass,
            Instruction::Mov(1, InstrParam::Value(42)),
            Instruction::Halt,
        ];
        let mut labels = HashMap::new();
        labels.insert(2, 2usize); // halt: instruction 2 -> byte 13
        labels.insert(1, 1usize); // mov: instruction 1 -> byte 1
        labels.insert(3, 0usize); // pass: instruction 0 -> byte 0

        let bytes = assemble(instrs, labels, 1).expect("assembly should succeed");

        assert_eq!(read_u64(&bytes, 4), 3); // label count
        assert_eq!(read_u64(&bytes, 12), 1); // hash 1
        assert_eq!(read_u64(&bytes, 20), 1); // mov offset
        assert_eq!(read_u64(&bytes, 28), 2); // hash 2
        assert_eq!(read_u64(&bytes, 36), 13); // halt offset
        assert_eq!(read_u64(&bytes, 44), 3); // hash 3
        assert_eq!(read_u64(&bytes, 52), 0); // pass offset
        assert_eq!(read_u64(&bytes, 60), 14); // instruction stream length
        assert_eq!(bytes.len(), 82);
    }

    #[test]
    fn rejects_labels_with_invalid_instruction_indices() {
        let mut labels = HashMap::new();
        labels.insert(1, 5usize);

        let result = assemble(vec![Instruction::Halt], labels, 1);

        assert_eq!(result, Err(AssembleError::InvalidLabelIndex));
    }

    #[test]
    fn assembles_instruction_stream() {
        let instrs = vec![
            Instruction::Mov(1, InstrParam::Value(42)),
            Instruction::Halt,
        ];

        let bytes = assemble(instrs, HashMap::new(), 1).expect("assembly should succeed");
        let instruction_len = read_u64(&bytes, 12) as usize;
        let stream = &bytes[20..];

        assert_eq!(instruction_len, stream.len());
        assert_eq!(
            stream,
            &[
                101, // mov opcode
                1, // destination register descriptor
                32, // value descriptor
                1, // r1
                42, 0, 0, 0, 0, 0, 0, 0, // value
                111, // halt opcode
            ]
        );
    }

    #[test]
    fn assembles_register_parameters() {
        let instrs = vec![Instruction::Read(
            2,
            InstrParam::Register(3),
            InstrParam::Value(0x10),
        )];

        let bytes = assemble(instrs, HashMap::new(), 1).expect("assembly should succeed");
        let instruction_len = read_u64(&bytes, 12) as usize;
        let stream = &bytes[20..];

        assert_eq!(instruction_len, stream.len());
        assert_eq!(
            stream,
            &[
                10, // read opcode
                1, // destination register descriptor
                16, // register parameter descriptor
                32, // value parameter descriptor
                2, // r2
                3, // r3
                0x10, 0, 0, 0, 0, 0, 0, 0, // value
            ]
        );
    }
}
