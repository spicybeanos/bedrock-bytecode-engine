# fixes

changes needed in both rust and c# versions
Rust is the source of truth, if the c# and rust implementation of a ft disagree, use rust, unless the rust implementation is a bug and c# is intended

## 1. hot crash (sandbox crashes)

### 1.1 integer div by 0 *both*
- math.rs:72 and math.rs:108 panic on div0
- BMath.cs:58 and BMath:71 throws, Program.cs does not catch
- Target: return RuntimeError:DivByZero
- rs: return `Result<u64,RuntimeError>`
- c#: check val ==0, and throw RuntimeErrorException(RuntimeError.DivByZero)

### 1.2 Int overflow *rs*
- rs: add/sub/mult (math.rs:9,36,54) panic
- target: always wrap
- rs: use `wrapping_add,wrapping_sub,wrapping_mul`
- c#: correct

### 1.3 shift counts >= 64 *both*
- rs: `<<=`/`>>=` (math.rs:126,134) panic
- c#: BMath.cs:83-90
- Target: `if count >= 64 return 0 else return x << count`

### 1.4 no bound checks on `pwrite` *rs*
- memory.rs:222 indexes `buff.data[k]` dir
- fix: return `OutOfBounds` if `k>=buff.data.len()`

### 1.5 Offset arithmetic overflow / truncation - [both]
Rust: k + 8 in readw/ writew/preadw/ pwritew (memory.rs:83, 107, :238, 266) overflows when the offset is near u64::MAX. The result is a debug panic, or a wrapped value that passes the check and then panics on the slice.
- Fix: if k.checked_add (8).map_or (true, lend] end > buff.len()) { return Err (OutOfBounds) }.
- C#: every memory op does int k = (int)ulong (Memory.cs:16 and the rest). Offsets of 232 or more truncate and silently read/write the wrong byte. Offsets that come out negative throw IndexOutOfRangeException / ArgumentOutOfRangeException, which nothing catches.
- Fix: keep k as ulong. Bounds-check against (ulong) buff. Length first, and only cast to int after the check passes. For word access use buff.Length < 8 Ilk > (ulong) (buff.Length - 8).
### 1.6 Syscalls on buffers shorter than 8 bytes - [both]
- Rust: read_u64 / read_i64/read_f64 (utils.rs:11-22) slice [0..8] and unwrap, so the host panics.
- C#: BitConverter. ToUInt64 etc. (VM.cs:359, :368, :377) throw ArgumentException, which nothing catches.
- Fix: in the .to_string syscalls, check buff.len () >= 8 and return OutOfBounds otherwise.
### 1.7 Huge allocations - [both]
- alloc / realloc / palloc / prealloc take the size straight from a register. alloc re 0xFFFFFFFFFFFFFFFF aborts Rust on capacity overflow and throws OverflowException / OutOfMemoryException in C#.
- Fix: add a MAX_ALLOC_SIZE constant (suggested 16 MiB per block; tine later) and a RuntimeError::AllocationTooLarge. Check the size before allocating in all four
instructions.

### 1.8 Panic/assert message with invalid UTF-8 [rs]
[utils.rs:31] (bedrock-rust/src/utils.rs#L31) [read_string calls String::from_utf8(...).unwrap(). Any panic/ assert whose message buffer holds non-UTF-8 bytes crashes the host.
-
Fix: use String::from_utf8_lossy(...).into_owned (). This matches C#, which already decodes lossily.

## 2. Correctness bugs shared by both
### 2.1 Labels resolve to source line numbers, not instruction indices - [both]
`:label` stores the **1-based source line** ([scanner.rs:236-239] (bedrock-rust/src/scanner.rs#L236-L239), [scanner.rs: 264] (bedrock-rust/src/ scanner.rs#L264); [Scanner.cs: 269-275] (csharp/Scanner.cs#L269-L275), [Scanner.cs:315] (csharp/Scanner.cs#L315)). But blank and whitespace-only lines don't emit an instruction ([scanner.rs: 181] (bedrock-rust/src/scanner. rs#L181), [Scanner.cs:175] (csharp/Scanner.cs#L175)). Each blank line above a label pushes jumps to it one instruction too far. Once the target passes the end of the program, the VM exits silently.
Today it only works with zero blank lines, because the label's Pass`
sits at index line 1 and the jump lands online, the next instruction.
- Fix: record instructions. len() at the moment the label line is finalized, before its Pass is pushed, and store that instead of line_number
Rust: pass instructions. len() into parse_preprocess_line and change PreProcesses:: Label { hash, line to hash, index}. Keep line on MemBlob for error reporting.
C#: same change in Finalizeline / ParsePreprocessLine. Add an Index field to PreProcess instead of reusing Line.
- add a test

### 2.2 `panic`/`assert` on last instruction is ignored [both]
- the run loop checks `state` only at ghe top of the next iter vm.rs:369-382, VM.cs:66-79, if panicing instr is last, loop exists and run suceeds
- fix: check state after `execute()`

### 2.3 Runtime error leave vm in `running` [both]
- a `RuntimeError` propogates out of `run()` wihtou changing `state`
- fix: add `VMState::Faulted(RuntimeError)`
    - c#: `Faulted` state classs holding the `RuntimeError` and set it before the error.
- run() on a faulted VM returns the stored error immdtly

### 2.4 ecall and import silently do nothing [both]
- fix: todo

### 2.5 call stack / data stack limit is off by one [rs]
- call and push (control.rs:41-45,57-60) push first and then check `len>= MAX` that leaves the value pushed on error and makes the effective limit 0xffff
- check len >= maxstacksize before pushig, c# alr does it

