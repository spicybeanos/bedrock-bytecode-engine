use crate::error::{ BuildErrorKind, RuntimeError };
use crate::utils::read_string;
use crate::vm_state::{ self, VMState };
use std::cell::RefCell;
use std::collections::{ HashMap, HashSet };
use std::rc::Rc;

#[derive(Clone, Copy, Eq, Hash, PartialEq,Debug)]
pub enum InstrParam {
    Register(u8),
    Value(u64),
}
impl InstrParam {
    pub fn to_opcode(&self) -> u8 {
        match self {
            InstrParam::Register(r) => 16,
            InstrParam::Value(_) => 32, 
        }
    }
}
#[derive(Eq, Hash, PartialEq, Clone,Debug)]
pub enum Instruction {
    Pass,
    // Memory (Local)
    Read(u8, InstrParam, InstrParam),
    Write(u8, InstrParam, InstrParam),
    Check(u8, InstrParam, InstrParam),
    Alloc(u8, InstrParam),
    Realloc(u8, InstrParam),
    Free(InstrParam),
    Vlen(u8, InstrParam),
    ReadW(u8, InstrParam, InstrParam),
    WriteW(u8, InstrParam, InstrParam),

    // Memory (Global Persistent)
    Palloc(u8, InstrParam),
    Prealloc(u8, InstrParam),
    Pfree(InstrParam),
    Pcheck(u8, InstrParam, InstrParam),
    Pread(u8, InstrParam, InstrParam),
    Pwrite(u8, InstrParam, InstrParam),
    PreadW(u8, InstrParam, InstrParam),
    PwriteW(u8, InstrParam, InstrParam),
    Pvlen(u8, InstrParam),
    Powner(u8, InstrParam),

    // Integer Math
    Add(u8, InstrParam),
    Sub(u8, InstrParam),
    Mult(u8, InstrParam),
    Div(u8, InstrParam),
    Mod(u8, InstrParam),
    Lshift(u8, InstrParam),
    Rshift(u8, InstrParam),
    Sqrt(u8, InstrParam),

    // Float Math
    Fadd(u8, InstrParam),
    Fsub(u8, InstrParam),
    Fmult(u8, InstrParam),
    Fdiv(u8, InstrParam),
    Fmod(u8, InstrParam),
    Fsqrt(u8, InstrParam),
    Finv(u8, InstrParam),

    // Logic & Comparison (Int)
    Eq(u8, InstrParam, InstrParam),
    Neq(u8, InstrParam, InstrParam),
    Lt(u8, InstrParam, InstrParam),
    Gt(u8, InstrParam, InstrParam),
    Lte(u8, InstrParam, InstrParam),
    Gte(u8, InstrParam, InstrParam),
    And(u8, InstrParam, InstrParam),
    Or(u8, InstrParam, InstrParam),
    Xor(u8, InstrParam, InstrParam),
    Not(u8, InstrParam),

    // Logic & Comparison (Float)
    Feq(u8, InstrParam, InstrParam),
    Fneq(u8, InstrParam, InstrParam),
    Flt(u8, InstrParam, InstrParam),
    Fgt(u8, InstrParam, InstrParam),
    Flte(u8, InstrParam, InstrParam),
    Fgte(u8, InstrParam, InstrParam),

    // Control Flow
    Jmp(u64),
    Jif(u8, u64),
    Jnif(u8, u64),
    Call(u64),
    Ret,
    Ecall(u64, u64),
    Push(InstrParam),
    Pop(u8),

    // Data & System
    Mov(u8, InstrParam),
    Itof(u8, u8),
    Ftoi(u8, u8),
    SyscallH(u64, InstrParam, InstrParam),
    Syscall1(u64, InstrParam, InstrParam),
    Import(u8, u64),

    Halt,
    Panic(u64, InstrParam),
    Assert(u8, u64, InstrParam),
}
// u8 -> 1
// u64 -> 8
// reg -> 16
// value -> 32
impl Instruction {
    pub fn to_opcode(&self) -> u8 {
        match self {
            Instruction::Pass => 1,
            // Memory (Local)
            Instruction::Read(_, _, _) => 10,
            Instruction::Write(_, _, _) => 11,
            Instruction::Check(_, _, _) => 12,
            Instruction::Alloc(_, _) => 13,
            Instruction::Realloc(_, _) => 14,
            Instruction::Free(_) => 15,
            Instruction::Vlen(_, _) => 16,
            Instruction::ReadW(_, _, _) => 17,
            Instruction::WriteW(_, _, _) => 18,

            // Memory (Global Persistent)
            Instruction::Palloc(_, _) => 21,
            Instruction::Prealloc(_, _) => 22,
            Instruction::Pfree(_) => 23,
            Instruction::Pcheck(_, _, _) => 24,
            Instruction::Pread(_, _, _) => 25,
            Instruction::Pwrite(_, _, _) => 26,
            Instruction::PreadW(_, _, _) => 27,
            Instruction::PwriteW(_, _, _) => 28,
            Instruction::Pvlen(_, _) => 29,
            Instruction::Powner(_, _) => 30,

            // Integer Math
            Instruction::Add(_, _) => 41,
            Instruction::Sub(_, _) => 42,
            Instruction::Mult(_, _) => 43,
            Instruction::Div(_, _) => 44,
            Instruction::Mod(_, _) => 45,
            Instruction::Lshift(_, _) => 46,
            Instruction::Rshift(_, _) => 47,
            Instruction::Sqrt(_, _) => 48,

            // Float Math
            Instruction::Fadd(_, _) => 51,
            Instruction::Fsub(_, _) => 52,
            Instruction::Fmult(_, _) => 53,
            Instruction::Fdiv(_, _) => 54,
            Instruction::Fmod(_, _) => 55,
            Instruction::Fsqrt(_, _) => 56,
            Instruction::Finv(_, _) => 57,

            // Logic & Comparison (Int)
            Instruction::Eq(_, _, _) => 61,
            Instruction::Neq(_, _, _) => 62,
            Instruction::Lt(_, _, _) => 63,
            Instruction::Gt(_, _, _) => 64,
            Instruction::Lte(_, _, _) => 65,
            Instruction::Gte(_, _, _) => 66,
            Instruction::And(_, _, _) => 67,
            Instruction::Or(_, _, _) => 68,
            Instruction::Xor(_, _, _) => 69,
            Instruction::Not(_, _) => 70,

            // Logic & Comparison (Float)
            Instruction::Feq(_, _, _) => 81,
            Instruction::Fneq(_, _, _) => 82,
            Instruction::Flt(_, _, _) => 83,
            Instruction::Fgt(_, _, _) => 84,
            Instruction::Flte(_, _, _) => 85,
            Instruction::Fgte(_, _, _) => 86,

            // Control Flow
            Instruction::Jmp(_) => 91,
            Instruction::Jif(_, _) => 92,
            Instruction::Jnif(_, _) => 93,
            Instruction::Call(_) => 94,
            Instruction::Ret => 95,
            Instruction::Ecall(_, _) => 96,
            Instruction::Push(_) => 97,
            Instruction::Pop(_) => 98,

            // Data & System
            Instruction::Mov(_, _) => 101,
            Instruction::Itof(_, _) => 102,
            Instruction::Ftoi(_, _) => 103,
            Instruction::SyscallH(_, _, _) => 104,
            Instruction::Syscall1(_, _, _) => 105,
            Instruction::Import(_, _) => 106,

            Instruction::Halt => 111,
            Instruction::Panic(_, _) => 112,
            Instruction::Assert(_, _, _) => 113,
        }
    }

    pub fn param_opcode(&self) -> Vec<u8> {
        match self {
            Instruction::Pass => [].to_vec(),
            // Memory (Local)
            Instruction::Read(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Write(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Check(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Alloc(_, p1) => [1, p1.to_opcode()].to_vec(),
            Instruction::Realloc(_, p1) => [1, p1.to_opcode()].to_vec(),
            Instruction::Free(p1) => [p1.to_opcode()].to_vec(),
            Instruction::Vlen(_, p1) => [1, p1.to_opcode()].to_vec(),
            Instruction::ReadW(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(), // Placeholder, as the actual parameter opcodes would depend on the parameters
            Instruction::WriteW(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),

            // Memory (Global Persistent)
            Instruction::Palloc(_, p1) => [1, p1.to_opcode()].to_vec(),
            Instruction::Prealloc(_, p1) => [1, p1.to_opcode()].to_vec(),
            Instruction::Pfree(p1) => [p1.to_opcode()].to_vec(),
            Instruction::Pcheck(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Pread(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Pwrite(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::PreadW(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::PwriteW(_, p1, p2) => [1, p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Pvlen(_, p1) => [1, p1.to_opcode()].to_vec(),
            Instruction::Powner(_, p1) => [1, p1.to_opcode()].to_vec(),

            // Integer Math
            Instruction::Add(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Sub(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Mult(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Div(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Mod(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Lshift(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Rshift(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Sqrt(_, p) => [1,p.to_opcode()].to_vec(),

            // Float Math
            Instruction::Fadd(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Fsub(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Fmult(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Fdiv(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Fmod(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Fsqrt(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Finv(_, p) => [1,p.to_opcode()].to_vec(),

            // Logic & Comparison (Int)
            Instruction::Eq(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Neq(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Lt(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Gt(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Lte(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Gte(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::And(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Or(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Xor(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Not(_, p) => [1,p.to_opcode()].to_vec(),

            // Logic & Comparison (Float)
            Instruction::Feq(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Fneq(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Flt(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Fgt(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Flte(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),
            Instruction::Fgte(_, p1, p2) => [1,p1.to_opcode(),p2.to_opcode()].to_vec(),

            // Control Flow
            Instruction::Jmp(_) => [8].to_vec(),
            Instruction::Jif(_, _) => [1, 8].to_vec(),
            Instruction::Jnif(_, _) => [1, 8].to_vec(),
            Instruction::Call(_) => [8].to_vec(),
            Instruction::Ret => [].to_vec(),
            Instruction::Ecall(_, _) => [8, 8].to_vec(),
            Instruction::Push(p) => [p.to_opcode()].to_vec(),
            Instruction::Pop(_) => [1].to_vec(),

            // Data & System
            Instruction::Mov(_, p) => [1,p.to_opcode()].to_vec(),
            Instruction::Itof(_, _) => [1,1].to_vec(),
            Instruction::Ftoi(_, _) => [1,1].to_vec(),
            Instruction::SyscallH(_, p1, p2) => [8,p1.to_opcode(), p2.to_opcode()].to_vec(), // Placeholder, as the actual parameter opcodes would depend on the parameters
            Instruction::Syscall1(_, p1, p2) => [8,p1.to_opcode(), p2.to_opcode()].to_vec(),
            Instruction::Import(_, _) => [1,8].to_vec(),

            Instruction::Halt => [].to_vec(),
            Instruction::Panic(_, p) => [8,p.to_opcode()].to_vec(),
            Instruction::Assert(_, _, p) => [1, 8,p.to_opcode()].to_vec(),
        }
    }

}

pub struct PVramEntry {
    pub owner_id: u64,
    pub data: Vec<u8>,
}

pub struct VM {
    pub id: u64, // Unique Mod ID
    pub reg: [u64; 256], // 64-bit registers
    pub pc: usize, // Program Counter
    pub vi_ram: HashMap<u64, Vec<u8>>, // Private memory
    // pub label_indexs: HashMap<u64, usize>, // label hash to pc
    pub stack: Vec<u64>, // Data stack
    pub call_stack: Vec<usize>, // Return addresses
    pub global: Rc<RefCell<GlobalState>>,
    pub state: VMState,
    pub next_handle: u64, // For generating unique handles for private memory
}

pub struct GlobalState {
    pub next_global_handle: u64, // For generating unique handles for global memory
    pub p_vram: HashMap<u64, PVramEntry>, // Shared memory
    // pub attendance: HashMap<u64, HashMap<u64, u64>>, // [ModHash][FuncHash] -> PC
    pub vm_ids: HashSet<u64>, // Set of all active VM IDs
}

impl GlobalState {
    pub fn new_shared() -> Rc<RefCell<GlobalState>> {
        Rc::new(
            RefCell::new(GlobalState {
                next_global_handle: 1,
                p_vram: HashMap::new(),
                // attendance: HashMap::new(),
                vm_ids: HashSet::new(),
            })
        )
    }
    pub fn new() -> GlobalState {
        GlobalState {
            next_global_handle: 1,
            p_vram: HashMap::new(),
            // attendance: HashMap::new(),
            vm_ids: HashSet::new(),
        }
    }
}

impl VM {
    pub fn new(id: u64, global: Rc<RefCell<GlobalState>>) -> Result<VM, BuildErrorKind> {
        if global.borrow().vm_ids.contains(&id) {
            return Err(BuildErrorKind::DuplicateVMId);
        }

        global.borrow_mut().vm_ids.insert(id);

        Ok(VM {
            reg: std::array::from_fn(|_| 0),
            pc: 0,
            id,
            vi_ram: HashMap::new(),
            // label_indexs: HashMap::new(),
            stack: Vec::new(),
            call_stack: Vec::new(),
            global,
            next_handle: 1,
            state: vm_state::VMState::Running,
        })
    }
    fn check_state(&self) -> Result<bool, RuntimeError> {
        match &self.state {
            VMState::Running => Ok(true),
            VMState::Halted => Ok(false),
            VMState::Panicked(code, msg) => {
                println!("VM Panicked <{}>: {}", code, msg);
                Err(RuntimeError::Panic(*code, msg.clone()))
            }
            VMState::Faulted(err) => Err(err.clone()),
        }
    }

    pub fn run(
        &mut self,
        instr: &Vec<Instruction>,
        label_indexs: &HashMap<u64, usize>,
        start: usize
    ) -> Result<u64, RuntimeError> {
        self.pc = start;
        let len = instr.len();

        while self.pc < len {
            if !self.check_state()? {
                return Ok(0);
            }
            if let Err(err) = self.execute(instr, &label_indexs) {
                self.state = VMState::Faulted(err.clone());
                return Err(err);
            }
            // Check after execute so a panic/assert/halt on the last instruction is honored.
            if !self.check_state()? {
                return Ok(0);
            }
        }

        // Honor a stored state even when run() is called with the pc past the end.
        self.check_state()?;
        return Ok(0);
    }
    pub fn execute(
        &mut self,
        instr: &Vec<Instruction>,
        label_indexs: &HashMap<u64, usize>
    ) -> Result<u64, RuntimeError> {
        let work = &instr[self.pc as usize];
        self.pc += 1;
        match work {
            //maths
            Instruction::Add(r, v2) => Ok(self.add(*r, v2)),
            Instruction::Fadd(r, v2) => Ok(self.fadd(*r, v2)),
            Instruction::Finv(r, v2) => Ok(self.finv(*r, v2)),
            Instruction::Sub(r, v2) => Ok(self.sub(*r, v2)),
            Instruction::Fsub(r, v2) => Ok(self.fsub(*r, v2)),
            Instruction::Mult(r, v2) => Ok(self.mult(*r, v2)),
            Instruction::Fmult(r, v2) => Ok(self.fmult(*r, v2)),
            Instruction::Div(r, v2) => self.div(*r, v2),
            Instruction::Fdiv(r, v2) => Ok(self.fdiv(*r, v2)),
            Instruction::Mod(r, v2) => self.modulous(*r, v2),
            Instruction::Fmod(r, v2) => Ok(self.fmodulous(*r, v2)),
            Instruction::Lshift(r, v2) => Ok(self.lshift(*r, v2)),
            Instruction::Rshift(r, v2) => Ok(self.rshift(*r, v2)),
            Instruction::Mov(r, v2) => Ok(self.mov(*r, v2)),
            Instruction::Sqrt(r, v2) => Ok(self.sqrt(*r, v2)),
            Instruction::Fsqrt(r, v2) => Ok(self.fsqrt(*r, v2)),

            Instruction::Itof(r, v2) => Ok(self.itof(*r, *v2)),
            Instruction::Ftoi(r, v2) => Ok(self.ftoi(*r, *v2)),

            Instruction::Eq(r, v1, v2) => Ok(self.eq(*r, v1, v2)),
            Instruction::Neq(r, v1, v2) => Ok(self.neq(*r, v1, v2)),
            Instruction::Gt(r, v1, v2) => Ok(self.gt(*r, v1, v2)),
            Instruction::Lt(r, v1, v2) => Ok(self.lt(*r, v1, v2)),
            Instruction::Gte(r, v1, v2) => Ok(self.gte(*r, v1, v2)),
            Instruction::Lte(r, v1, v2) => Ok(self.lte(*r, v1, v2)),

            Instruction::And(r, v1, v2) => Ok(self.and(*r, v1, v2)),
            Instruction::Or(r, v1, v2) => Ok(self.or(*r, v1, v2)),
            Instruction::Xor(r, v1, v2) => Ok(self.xor(*r, v1, v2)),
            Instruction::Not(r, v1) => Ok(self.not(*r, v1)),

            Instruction::Feq(r, v1, v2) => Ok(self.feq(*r, v1, v2)),
            Instruction::Fneq(r, v1, v2) => Ok(self.fneq(*r, v1, v2)),
            Instruction::Fgt(r, v1, v2) => Ok(self.fgt(*r, v1, v2)),
            Instruction::Flt(r, v1, v2) => Ok(self.flt(*r, v1, v2)),
            Instruction::Fgte(r, v1, v2) => Ok(self.fgte(*r, v1, v2)),
            Instruction::Flte(r, v1, v2) => Ok(self.flte(*r, v1, v2)),

            //memory
            Instruction::Read(r, addr, k) => self.read(*r, addr, k),
            Instruction::Write(r, addr, k) => self.write(*r, addr, k),
            Instruction::Check(r, addr, k) => self.check(*r, addr, k),
            Instruction::Alloc(r, size) => self.alloc(*r, size),
            Instruction::Realloc(r, size) => self.realloc(*r, size),
            Instruction::Free(addr) => self.free(addr),
            Instruction::Vlen(r, loc) => Ok(self.vlen(*r, loc)),
            Instruction::ReadW(r, addr, k) => self.readw(*r, addr, k),
            Instruction::WriteW(r, addr, k) => self.writew(*r, addr, k),

            Instruction::Palloc(r, size) => self.palloc(*r, size),
            Instruction::Prealloc(r, size) => self.prealloc(*r, size),
            Instruction::Pfree(r) => self.pfree(r),
            Instruction::Pcheck(r, addr, k) => self.pcheck(*r, addr, k),
            Instruction::Pread(r, addr, k) => self.pread(*r, addr, k),
            Instruction::Pwrite(r, addr, k) => self.pwrite(*r, addr, k),
            Instruction::PreadW(r, addr, k) => self.preadw(*r, addr, k),
            Instruction::PwriteW(r, addr, k) => self.pwritew(*r, addr, k),
            Instruction::Pvlen(r, loc) => Ok(self.pvlen(*r, loc)),
            Instruction::Powner(r, loc) => self.powner(*r, loc),

            //control flow
            Instruction::Jmp(jmp_hash) => self.jmp(*jmp_hash, label_indexs),
            Instruction::Jif(r, jmp_hash) => self.jif(*r, *jmp_hash, label_indexs),
            Instruction::Jnif(r, jmp_hash) => self.jnif(*r, *jmp_hash, label_indexs),
            Instruction::Call(jmp_hash) => self.call(*jmp_hash, label_indexs),
            Instruction::Ret => self.ret(),
            Instruction::Ecall(_, _) => Err(RuntimeError::UnsupportedInstruction),
            Instruction::Push(value_p) => self.push(*value_p),
            Instruction::Pop(r) => self.pop(*r),

            Instruction::SyscallH(h, handle, dest) => self.syscallh(*h, *handle, *dest),
            Instruction::Syscall1(h, arg, dest) => self.syscall1(*h, *arg, *dest),
            Instruction::Import(_, _) => Err(RuntimeError::UnsupportedInstruction),

            Instruction::Pass => Ok(0),

            Instruction::Halt => {
                self.state = VMState::Halted;
                Ok(0)
            }
            Instruction::Panic(code, msg) => {
                let m_addr = self.resolve_param(msg);
                let mut message: String = "<no message provided>".to_string();
                if m_addr != 0 {
                    let opp_m_buff = self.vi_ram.get(&m_addr);
                    match opp_m_buff {
                        Some(buff) => {
                            message = read_string(buff, 0, buff.len());
                        }
                        None => {
                            message = format!("<invalid message address: {}>", m_addr);
                        }
                    }
                }

                self.state = VMState::Panicked(*code, message);
                Ok(0)
            }
            Instruction::Assert(reg, code, msg) => {
                let val = self.reg[*reg as usize];
                if val == 0 {
                    let m_addr = self.resolve_param(msg);
                    let mut m_text: String = "<no message provided>".to_string();
                    if m_addr != 0 {
                        let opp_m_buff = self.vi_ram.get(&m_addr);
                        match opp_m_buff {
                            Some(buff) => {
                                m_text = read_string(buff, 0, buff.len());
                            }
                            None => {
                                m_text = format!("<invalid message address: {}>", m_addr);
                            }
                        }
                    }

                    self.state = VMState::Panicked(
                        *code,
                        format!("Assertion failed at reg {}: {}", *reg, m_text)
                    );
                }
                Ok(0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::RuntimeError;
    use crate::vm_state::VMState;

    fn test_vm() -> VM {
        VM::new(1, GlobalState::new_shared()).expect("vm should be created")
    }

    #[test]
    fn runtime_error_sets_faulted_state() {
        let mut vm = test_vm();
        let instr = vec![
            Instruction::Mov(1, InstrParam::Value(10)),
            Instruction::Div(1, InstrParam::Value(0)),
            Instruction::Halt,
        ];
        let labels = HashMap::new();

        assert_eq!(vm.run(&instr, &labels, 0), Err(RuntimeError::DivByZero));
        assert!(matches!(
            &vm.state,
            VMState::Faulted(RuntimeError::DivByZero)
        ));

        // A faulted VM returns the stored error immediately on the next run.
        assert_eq!(vm.run(&instr, &labels, 0), Err(RuntimeError::DivByZero));
    }

    #[test]
    fn panic_on_last_instruction_is_reported() {
        let mut vm = test_vm();
        let instr = vec![Instruction::Panic(7, InstrParam::Value(0))];
        let labels = HashMap::new();

        assert_eq!(
            vm.run(&instr, &labels, 0),
            Err(RuntimeError::Panic(7, "<no message provided>".to_owned()))
        );
    }

    #[test]
    fn unsupported_instructions_fault() {
        let labels = HashMap::new();

        let mut ecall_vm = test_vm();
        let ecall = vec![Instruction::Ecall(0, 0), Instruction::Halt];
        assert_eq!(
            ecall_vm.run(&ecall, &labels, 0),
            Err(RuntimeError::UnsupportedInstruction)
        );
        assert!(matches!(
            &ecall_vm.state,
            VMState::Faulted(RuntimeError::UnsupportedInstruction)
        ));

        let mut import_vm = test_vm();
        let import = vec![Instruction::Import(0, 0), Instruction::Halt];
        assert_eq!(
            import_vm.run(&import, &labels, 0),
            Err(RuntimeError::UnsupportedInstruction)
        );
        assert!(matches!(
            &import_vm.state,
            VMState::Faulted(RuntimeError::UnsupportedInstruction)
        ));
    }
}
