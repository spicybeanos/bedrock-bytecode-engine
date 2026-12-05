# The Bedrock Bytecode Scanner

This document describes the scanner implemented in
[`bedrock-rust/src/scanner.rs`](bedrock-rust/src/scanner.rs). The Rust
implementation is treated as the source of truth. The C# port in
[`csharp/Scanner.cs`](csharp/Scanner.cs) is compared at the end.

The scanner is a single-pass, character-by-character reader. It is **not** a
separate lexer plus parser: it tokenizes one line at a time and immediately
builds either an `Instruction` or a preprocessor command.

## 1. Entry point and output

```rust
pub fn construct_from_text(
    id: u64,
    global: Rc<RefCell<GlobalState>>,
    text: &Vec<char>,
) -> Result<(VM, Vec<Instruction>, HashMap<u64, usize>, HashMap<u64, Vec<u8>>), BuildError>
```

The four returned values are:

| Value | Meaning |
| --- | --- |
| `VM` | Newly created VM with the given `id`, sharing `global`. Its registers are zeroed, `pc` is `0`, and `vi_ram` is empty. The caller injects the returned blobs into `vi_ram`. |
| `Vec<Instruction>` | Instructions in source order. Blank/whitespace-only lines produce nothing. On a successful parse, every preprocessor line produces exactly one `Instruction::Pass`. |
| `HashMap<u64, usize>` | Label map: FNV-1a hash of the label name to an **instruction index** (not a source line and not a byte offset). |
| `HashMap<u64, Vec<u8>>` | Blob map: FNV-1a hash of a `:string` or `:buff` name to its bytes. The caller owns injection into `vi_ram`. |

The CLI ([`bedrock-rust/src/main.rs`](bedrock-rust/src/main.rs)) reads a
`.bdt` file as UTF-8 text, converts it with `content.chars().collect()`, and
calls `construct_from_text(1, global, &text)`. It then inserts every entry of
the returned blob map into `vm.vi_ram` before calling `vm.run`.

If a VM with the same `id` already exists in `global.vm_ids`, `VM::new`
returns `BuildErrorKind::DuplicateVMId` before any text is scanned. This error
has no line number.

`VM::new` immediately inserts the ID into `global.vm_ids`, and there is no
`Drop` implementation that removes it. Consequently, if scanning later fails,
the returned `VM` is dropped but the ID remains registered in `global`; a
retry with the same ID will then fail with `DuplicateVMId`.

## 2. Scanner state

The scanner keeps these pieces of state:

| Variable | Purpose |
| --- | --- |
| `index` | Current position in the `Vec<char>`. |
| `len` | Number of characters. |
| `cur` | Current token buffer. |
| `pre_proccess` | Whether the current line is a preprocessor line. (The field in the source is misspelled `pre_proccess`.) |
| `line_start` | Whether no character has been consumed on the current line yet. |
| `in_quotes` | Whether a `"` has been seen and not yet closed. |
| `line_number` | 1-based source line, used only for errors. |
| `str_line` | Tokens for a normal instruction line. |
| `str_preproc` | Tokens for a preprocessor line. |
| `pre_proccess_cmds` | Pending `:string`, `:buff`, and `:label` commands. |
| `instructions` | Output instruction list. |

`line_start` starts as `true`. It is set to `false` by **every** character,
including a leading space or tab. Therefore a preprocessor `:` is only
recognized when it is the literal first character of the line, in column 1.
Leading whitespace turns the line into a normal instruction line.

## 3. Character-by-character behavior

For each character, the scanner behaves as follows:

| Character | Condition | Action |
| --- | --- | --- |
| space or tab | not in quotes | Flush `cur` into the current token list. Set `line_start = false`. |
| space or tab | in quotes | Append the character to `cur`. Set `line_start = false`. |
| `\n` | any | Flush `cur`; finalize the line; reset `pre_proccess = false`, `line_start = true`, `in_quotes = false`; increment `line_number`. |
| `\r` | any | Flush `cur`; finalize the line; reset the same flags; if the next character is `\n`, skip it; increment `line_number`. |
| `:` | `line_start == true` | Set `pre_proccess = true`. The colon itself is **not** added to `cur`. Set `line_start = false`. |
| `:` | `line_start == false` | Append `:` to `cur`. Set `line_start = false`. |
| `"` | any | Toggle `in_quotes`; append `"` to `cur`; set `line_start = false`. |
| anything else | any | Append the character to `cur`; set `line_start = false`. |

After the loop, the scanner flushes the final token and finalizes the final
line. This means a file without a trailing newline is still processed.

### 3.1 Tokenization details

- Tokens are split on spaces and tabs **outside** quotes.
- Quotes are toggles, not string delimiters in the tokenizer. A quote
  character is kept in the token.
- Consequently `"hello world"` becomes two tokens: `"hello` and `world"`.
  The quote characters remain part of both tokens.
- There is no escape handling. A backslash is an ordinary character.
- A newline always resets `in_quotes`, so a quoted region cannot span lines.
  If a line ends with an unclosed quote, the opening quote stays in the token,
  and the next line starts with `in_quotes = false`.
- CRLF is treated as one line ending (`\r` finalizes and skips the following
  `\n`). LF alone and CR alone also end a line.
- Empty tokens are never emitted: `push_current_token` returns immediately if
  `cur` is empty.
- There is no comment syntax. `#`, `;`, `//`, and similar text are ordinary
  token characters.

### 3.2 Line classification

A line is one of three things:

1. **Blank line** — no tokens in either list after finalization. It produces
   no instruction and does not affect label indices.
2. **Preprocessor line** — its first character is `:`. Tokens are collected in
   `str_preproc`. A preprocessor line always pushes `Instruction::Pass`,
   even if the line is just `:`.
3. **Instruction line** — any other line with tokens. Tokens are collected in
   `str_line` and passed to the instruction decoder.

A whitespace-only line is blank, because flushing empty tokens emits nothing.

## 4. Line finalization

`finalize_line` does the following:

- If `pre_proccess` is true:
  - If `str_preproc` is non-empty, parse it with
    `parse_preprocess_line(str_preproc, pre_proccess_cmds, line_number,
    instructions.len())`.
  - Always push `Instruction::Pass`.
- Otherwise, if `str_line` is non-empty, pass it to
  `instruction_from_string`.
- Clear both token lists.

The `instructions.len()` argument is captured **before** the `Pass` is pushed.
Therefore a label defined on a preprocessor line points at the `Pass`
instruction for that same line. For example, with no preceding lines:

```text
:label start
mov r1 42
halt
```

the instruction list is:

```text
0: Pass        <- :label start points here
1: Mov(1, 42)
2: Halt
```

and the label map is `{ hash("start"): 0 }`. Jumping to `start` executes the
`Pass`, then `mov`, then `halt`.

## 5. Preprocessor directives

A preprocessor line starts with `:`, and the first token after the colon is
the directive name. The colon is removed by the tokenizer when it is the first
character of the line.

The recognized directives are lowercase and case-sensitive:

```text
:string <name> <value tokens...>
:buff   <name> <number tokens...>
:label  <name>
```

Any other directive name produces `BuildErrorKind::InvalidParameter`.

Directives are only **recorded** while scanning. They are resolved after the
entire file has been scanned, in source order, by `apply_preprocess_cmds`,
which returns the label map and the blob map. The scanner does not touch
`vi_ram`. This means a directive may appear after the instruction that
references its symbol; the reference is just a hash.

### 5.1 `:string`

```text
:string <name> <value tokens...>
```

- `name` is token 1, used verbatim (no prefix stripping).
- The value is all tokens from index 2 onward, joined with single spaces.
- If there are no value tokens or the joined value is empty, the error is
  `InvalidOrMissingParameter`.
- If the joined value both starts and ends with `"`, exactly one quote is
  removed from each end. Otherwise the joined text is used unchanged.
- There is no escape processing, so `\n`, `\"`, etc. are not interpreted.
- The result is stored as UTF-8 bytes in the returned blob map under
  `hash_string_vm(name)`. No null terminator is appended. The caller injects
  it into `vm.vi_ram`.
- An explicitly empty quoted value, `:string s ""`, is accepted: the joined
  raw value is `""` (non-empty before stripping), and stripping both quotes
  produces an empty byte string.
- The overhead of the quotes means a value such as `"a" "b"` becomes
  `a" "b`: only the outermost quotes are stripped.

Example:

```text
:string greeting "hello world"
```

Tokenization produces value tokens `"hello` and `world"`. Joining gives
`"hello world"`, and stripping the outer quotes stores `hello world`
(`b"hello world"`).

### 5.2 `:buff`

```text
:buff <name> <number tokens...>
```

- `name` is token 1, used verbatim.
- The value is all tokens from index 2 onward, joined with single spaces.
- If there are no value tokens or the joined value is empty, the error is
  `InvalidOrMissingParameter`.
- At apply time the joined string is split on Unicode whitespace, and each
  piece is converted to one byte by `parse_blob_number`.
- The bytes are stored in the returned blob map under `hash_string_vm(name)`.
  The caller injects them into `vm.vi_ram`.

Each blob number is parsed as follows:

| Form | Rule |
| --- | --- |
| `0x...` or `0X...` | Parsed as hexadecimal into a `u8`. Values above `0xFF` fail. |
| Contains `.` | Parsed as `f64`. It must be in `0.0..=255.0`. It is then cast to `u8`, which truncates toward zero. |
| Otherwise | Parsed as `i64`. It must be in `0..=255`. |

A failed conversion produces `InvalidParameter`, reported on the line of the
`:buff` directive (the line number is stored in the pending command).

Quotes are not stripped for `:buff`; a quoted number such as `"65"` is not a
valid number.

Examples:

```text
:buff b1 0x41 66 67.9
```

stores `[0x41, 66, 67]` (`67.9` truncates to `67`).

### 5.3 `:label`

```text
:label <name>
```

- `name` is token 1, used verbatim.
- The name is hashed with `hash_string_vm(name)`.
- The value is `instructions.len()` at the moment the label line is
  finalized, before that line's `Pass` is appended.
- The mapping is stored in the returned label map.
- Extra tokens after the name are ignored.
- Missing name produces `InvalidOrMissingParameter`.

Label names are not stored in `vi_ram` and are not memory symbols. Conversely,
`:string` and `:buff` names are not labels.

Because the scanner returns instruction indices, not source lines, blank lines
and whitespace-only lines do not shift labels. Only instructions and
preprocessor `Pass` lines occupy indices.

If the same label name is defined more than once, each definition is inserted
into the map in source order, so the **last** definition wins.

### 5.4 Memory directive application order

All `:string`, `:buff`, and `:label` commands are applied after scanning, in
the order they appeared. Memory directives insert into the returned blob map,
so a later declaration with the same name overwrites an earlier one. Labels
insert into the label map with the same last-wins behavior. A memory name and
a label name may have the same hash without conflict because they live in
different maps. The blob map is injected into `vm.vi_ram` by the caller
(`main`), not by the scanner.

### 5.5 Unused function

`preprocess_lines()` exists in `scanner.rs` but is not called by the scanner
and returns empty values. It has no effect on language behavior.

## 6. Parameter grammar

There are three parameter resolvers. Which one is used depends on the operand
position in the instruction table.

### 6.1 `REG` — `resolve_param_reg`

`REG` accepts only a register name:

```text
r<decimal u8>
```

- The token is trimmed.
- An empty token fails with `InvalidParameter`.
- The token must start with lowercase `r`.
- The remainder must parse as a `u8` (`0..=255`).
- Examples: `r0`, `r1`, `r255`.
- Rejected examples: `R1`, `r`, `r256`, `r-1`, `reg1`, `0x10`, `.reg`.

The resolved value is a `u8` stored directly in the instruction.

### 6.2 `PARAM` — `resolve_param`

`PARAM` is used for general operands and can be a register or a value:

```text
PARAM := '.' symbol
       | 'r' u8
       | ('0x' | '0X') hex-u64
       | float-containing-dot
       | decimal-i64
       | decimal-u64
```

Resolution is performed in this exact order after trimming:

1. Empty token → `InvalidParameter`.
2. Starts with `.` → `InstrParam::Value(hash_string_vm(rest))`.
   - The dot is removed before hashing.
   - Because this happens before the float rule, `.5` is a symbol hash, not
     the float `0.5`.
3. Starts with `r` → parse the remainder as `u8` and produce
   `InstrParam::Register(n)`.
   - `r1.5` fails here rather than becoming a float.
4. Starts with `0x` or `0X` → parse the remainder as hexadecimal `u64` and
   produce `InstrParam::Value(n)`.
   - `0x1.5` fails here rather than becoming a float.
5. Contains `.` → parse as `f64` and produce
   `InstrParam::Value(f64::to_bits(value))`.
   - Examples that take this branch: `1.5`, `-1.5`, `1.`.
   - A token such as `1e3` has no dot, so it never reaches this branch and is
     instead attempted as an integer.
   - The IEEE-754 bit pattern is stored as a `u64`.
6. Tries `i64` parse → `InstrParam::Value(value as u64)`.
   - Negative values wrap into two's-complement `u64`, e.g. `-1` becomes
     `18446744073709551615`.
   - A leading `+` is accepted by Rust's integer parser.
7. Tries `u64` parse → `InstrParam::Value(value)`.
   - This covers positive values larger than `i64::MAX`.
8. Anything else → `InvalidParameter`.

Note that `:symbol` is **not** accepted by `resolve_param`. A colon-prefixed
symbol is only accepted in a `TARGET` position.

### 6.3 `TARGET` — `resolve_param_u64_or_hash`

`TARGET` is used for jump/call destinations, syscall IDs, panic/assert codes,
and import identifiers:

```text
TARGET := ':' symbol
        | '.' symbol
        | ('0x' | '0X') hex-u64
        | decimal-u64
```

Resolution is performed in this exact order after trimming:

1. Empty token → `InvalidParameter`.
2. Starts with `:` → `hash_string_vm(rest)`.
3. Starts with `.` → `hash_string_vm(rest)`.
4. Starts with `0x` or `0X` → parse as hexadecimal `u64`.
5. Parse as decimal `u64`.
6. Anything else → `InvalidParameter`.

`TARGET` does not accept registers, floats, or negative numbers. `:foo` and
`.foo` produce the same hash.

### 6.4 Symbol hashing

`hash_string_vm` is FNV-1a 64-bit over the UTF-8 bytes of the symbol text
after removing the first prefix character:

```text
offset basis = 0xcbf29ce484222325
prime        = 0x00000100000001B3

hash = offset_basis
for each byte:
    hash = (hash XOR byte) * prime  (wrapping)
```

Hashing is case-sensitive and performs no normalization. `foo`, `Foo`, and
`FOO` are different symbols.

Directive names are hashed verbatim. In particular, `:string foo` is stored
under `hash("foo")`, while `:string .foo` would be stored under
`hash(".foo")`, which does not match a later `.foo` reference (that produces
`hash("foo")`). Use the bare name in declarations.

### 6.5 Empty-symbol quirk

A lone `.` or a lone `:` is accepted by the symbol rules, because stripping
the prefix leaves the empty string. It hashes to the FNV-1a offset basis
(`0xcbf29ce484222325`) rather than producing an error.

## 7. Instruction grammar

A normal instruction line is tokenized by the rules in section 3, then
decoded by matching the first token exactly against the table below. Matching
is case-sensitive; all mnemonics are lowercase.

Operand columns use the resolvers from section 6:

- `REG` = `resolve_param_reg`
- `PARAM` = `resolve_param`
- `TARGET` = `resolve_param_u64_or_hash`

Missing required operands produce `InvalidOrMissingParameter`. Extra tokens
are ignored. For example, `halt anything` is still `Halt`, and
`ret 1 2 3` is still `Ret`.

The scanner has no mnemonic named `pass`. `Instruction::Pass` is emitted only
for preprocessor lines (the `""` match arm in `instruction_from_string` is
unreachable from normal tokenization because empty tokens are never emitted).

### 7.1 Instruction table

| Mnemonic(s) | Operands | Rust variant | Opcode |
| --- | --- | --- | ---: |
| `read` | `REG PARAM PARAM` | `Read` | 10 |
| `write` | `REG PARAM PARAM` | `Write` | 11 |
| `check` | `REG PARAM PARAM` | `Check` | 12 |
| `alloc` | `REG PARAM` | `Alloc` | 13 |
| `realloc` | `REG PARAM` | `Realloc` | 14 |
| `free` | `PARAM` | `Free` | 15 |
| `vlen` | `REG PARAM` | `Vlen` | 16 |
| `readw` / `oread` | `REG PARAM PARAM` | `ReadW` | 17 |
| `writew` / `owrite` | `REG PARAM PARAM` | `WriteW` | 18 |
| `palloc` | `REG PARAM` | `Palloc` | 21 |
| `prealloc` | `REG PARAM` | `Prealloc` | 22 |
| `pfree` | `PARAM` | `Pfree` | 23 |
| `pcheck` | `REG PARAM PARAM` | `Pcheck` | 24 |
| `pread` | `REG PARAM PARAM` | `Pread` | 25 |
| `pwrite` | `REG PARAM PARAM` | `Pwrite` | 26 |
| `preadw` | `REG PARAM PARAM` | `PreadW` | 27 |
| `pwritew` | `REG PARAM PARAM` | `PwriteW` | 28 |
| `pvlen` | `REG PARAM` | `Pvlen` | 29 |
| `powner` | `REG PARAM` | `Powner` | 30 |
| `add` | `REG PARAM` | `Add` | 41 |
| `sub` | `REG PARAM` | `Sub` | 42 |
| `mult` | `REG PARAM` | `Mult` | 43 |
| `div` | `REG PARAM` | `Div` | 44 |
| `mod` | `REG PARAM` | `Mod` | 45 |
| `lshift` | `REG PARAM` | `Lshift` | 46 |
| `rshift` | `REG PARAM` | `Rshift` | 47 |
| `sqrt` | `REG PARAM` | `Sqrt` | 48 |
| `fadd` | `REG PARAM` | `Fadd` | 51 |
| `fsub` | `REG PARAM` | `Fsub` | 52 |
| `fmult` | `REG PARAM` | `Fmult` | 53 |
| `fdiv` | `REG PARAM` | `Fdiv` | 54 |
| `fmod` | `REG PARAM` | `Fmod` | 55 |
| `fsqrt` | `REG PARAM` | `Fsqrt` | 56 |
| `finv` | `REG PARAM` | `Finv` | 57 |
| `eq` | `REG PARAM PARAM` | `Eq` | 61 |
| `neq` | `REG PARAM PARAM` | `Neq` | 62 |
| `lt` | `REG PARAM PARAM` | `Lt` | 63 |
| `gt` | `REG PARAM PARAM` | `Gt` | 64 |
| `lte` | `REG PARAM PARAM` | `Lte` | 65 |
| `gte` | `REG PARAM PARAM` | `Gte` | 66 |
| `and` | `REG PARAM PARAM` | `And` | 67 |
| `or` | `REG PARAM PARAM` | `Or` | 68 |
| `xor` | `REG PARAM PARAM` | `Xor` | 69 |
| `not` | `REG PARAM` | `Not` | 70 |
| `feq` | `REG PARAM PARAM` | `Feq` | 81 |
| `fneq` | `REG PARAM PARAM` | `Fneq` | 82 |
| `flt` | `REG PARAM PARAM` | `Flt` | 83 |
| `fgt` | `REG PARAM PARAM` | `Fgt` | 84 |
| `flte` | `REG PARAM PARAM` | `Flte` | 85 |
| `fgte` | `REG PARAM PARAM` | `Fgte` | 86 |
| `jmp` | `TARGET` | `Jmp` | 91 |
| `jif` | `REG TARGET` | `Jif` | 92 |
| `jnif` | `REG TARGET` | `Jnif` | 93 |
| `call` | `TARGET` | `Call` | 94 |
| `ret` | none | `Ret` | 95 |
| `ecall` | `TARGET TARGET` | `Ecall` | 96 |
| `push` | `PARAM` | `Push` | 97 |
| `pop` | `REG` | `Pop` | 98 |
| `mov` | `REG PARAM` | `Mov` | 101 |
| `itof` | `REG REG` | `Itof` | 102 |
| `ftoi` | `REG REG` | `Ftoi` | 103 |
| `syscallh` | `TARGET PARAM PARAM` | `SyscallH` | 104 |
| `syscall1` | `TARGET PARAM PARAM` | `Syscall1` | 105 |
| `import` | `REG TARGET` | `Import` | 106 |
| `halt` | none | `Halt` | 111 |
| `panic` | `TARGET PARAM` | `Panic` | 112 |
| `assert` | `REG TARGET PARAM` | `Assert` | 113 |

`readw`/`oread` and `writew`/`owrite` are the only mnemonic aliases. There is
no `mul`, `fmul`, `shl`, `shr`, `pass`, `nop`, or inline `label` mnemonic.

### 7.2 Operand storage

`InstrParam` is either `Register(u8)` or `Value(u64)`. When an instruction is
later assembled:

- `InstrParam::Register` has parameter opcode `16`.
- `InstrParam::Value` has parameter opcode `32`.
- Fixed `u8` register operands use opcode `1`.
- Fixed `u64` operands (targets/hashes) use opcode `8`.
- `Pass` has no operands.

The opcode numbers above come from `Instruction::to_opcode()` and
`Instruction::param_opcode()` in [`bedrock-rust/src/vm.rs`](bedrock-rust/src/vm.rs).
The scanner only produces the `Instruction` values; assembly is a separate
stage.

## 8. Errors

The scanner returns `Result<_, BuildError>`. `BuildError` holds:

- `BuildErrorKind`
- an optional 1-based line number

Relevant kinds:

| Kind | When |
| --- | --- |
| `UnkownInstruction` | First token of a normal line is not in the instruction table. (Spelling in the source is `Unkown`, not `Unknown`.) |
| `InvalidParameter` | Unknown preprocessor directive; malformed register; malformed number; failed symbol/float parse; invalid blob byte. |
| `InvalidOrMissingParameter` | A required operand or directive name is missing; a `:string`/`:buff` value token list is empty. |
| `FileSizeLT0` | Defensive char lookup failure; not reachable for a well-formed `Vec<char>` iteration. |
| `DuplicateVMId` | `VM::new` sees an ID already registered in `GlobalState`. No line number. |

Line numbers are attached with `BuildError::at_line(line_number)`, which only
sets the line if one is not already present. Instruction decode errors are
reported on the line being finalized. `:buff` number errors are reported on
the stored line of the `:buff` directive.

A missing required operand is an error; there are no optional operands. Extra
tokens after the last operand a mnemonic reads are simply ignored.

## 9. Worked example

Source:

```text
:string greeting "hello world"
:buff data 0x41 66 67.9

:label start
mov r1 .greeting
mov r2 .data
jmp .start
```

Scanning produces the following instruction list:

```text
0: Pass                          <- :string
1: Pass                          <- :buff
2: Pass                          <- :label start
3: Mov(1, Value(hash("greeting")))
4: Mov(2, Value(hash("data")))
5: Jmp(hash("start"))
```

The returned label map is:

```text
{ hash("start"): 2 }
```

The returned blob map contains:

```text
hash("greeting") -> b"hello world"
hash("data")     -> [0x41, 66, 67]
```

The CLI inserts those entries into `vm.vi_ram` before running.

Note:

- The blank line between `:buff` and `:label` produces nothing and does not
  shift the label index.
- The label index is `2`, the position of its own `Pass`, not `3` (the `mov`)
  and not the source line number `4`.
- `mov r2 :data` would be rejected: `:data` is a `TARGET` form, and `mov`'s
  second operand is a `PARAM`. That is why the example uses `mov r2 .data`.
- `jmp .start` and `jmp :start` both hash the bare name `start` and are
  equivalent.

## 10. Exact language summary

The accepted language is a line-oriented assembly DSL with these properties:

- Lines end with `\n`, `\r`, or `\r\n`.
- The only state carried between lines is the label/memory declaration list
  and the output instruction list.
- A line whose first character is `:` is classified as a preprocessor line;
  on a successful parse it contributes one `Pass` instruction.
- A normal line is a whitespace-separated mnemonic plus operands.
- Tokens are split on space/tab outside quotes. Quotes toggle and are retained;
  they are not general string delimiters and support no escapes.
- Blank and whitespace-only lines are ignored.
- Comments do not exist.
- Instruction and directive names are lowercase and case-sensitive.
- Registers are `r0` through `r255`.
- Values may be `.symbol`, `rN`, `0x`/`0X` hexadecimal, dotted floats, or
  decimal integers (signed or unsigned).
- Targets may be `:symbol`, `.symbol`, hexadecimal, or unsigned decimal.
- Labels are declared only with `:label name` and resolve to instruction
  indices. Labels are not inline statements.
- Memory is declared only with `:string name value...` and
  `:buff name byte...`; both are returned in the blob map under the FNV-1a
  hash of the name. The caller injects them into `vm.vi_ram`.
- There is no validation that a label name or memory name was ever declared;
  a reference is simply a hash. There is also no duplicate-definition error.

## 11. Rust vs. C# implementation notes

The C# port in [`csharp/Scanner.cs`](csharp/Scanner.cs) implements the same
language with the following interface and minor differences:

- Rust returns `(VM, Vec<Instruction>, HashMap<u64, usize>,
  HashMap<u64, Vec<u8>>)` and leaves `vi_ram` injection to the caller. C#
  returns `(VM, List<Instruction>)`, stores the label map in
  `VM.LabelIndexs`, and still injects blobs into `VM.ViRam` inside
  `ConstructFromText`.
- Rust uses `Vec<char>` (Unicode scalar values) and `chars().count()`-style
  indexing. C# uses UTF-16 `string` indexing and `text.Length`. For ASCII
  source the behavior is identical; for non-BMP characters the internal index
  units differ, though token content is preserved.
- Both use `instructions.Count` / `instructions.len()` as the label index
  before pushing the preprocessor `Pass`, so blank-line handling is the same
  in the current code.
- Rust's `:buff` apply step uses `str::split_whitespace`, which splits on
  Unicode whitespace. C# splits only on space and tab. For ordinary ASCII
  blobs the results match.
- Rust uses `BuildError`/`Result`; C# throws `BuildErrorException`.
  The Rust spelling `UnkownInstruction` corresponds to C#'s
  `UnknownInstruction`.
- In `:string`, Rust removes the outer quotes with `strip_prefix` /
  `strip_suffix`. C# checks `StartsWith` / `EndsWith` and then calls
  `Substring(1, raw.Length - 2)`. Degenerate inputs such as a single quote
  character are handled differently: Rust leaves the quote in place, while
  C# can throw an argument-range exception. For normal quoted strings the
  result is the same.
- Rust has an unused `preprocess_lines()` function. It has no C# equivalent
  behavior.
- Both hash names and symbols with FNV-1a 64 over UTF-8 bytes after stripping
  the leading `.` or `:` where applicable. Directive declaration names are
  hashed verbatim in both.

## 12. Common pitfalls

1. **Colon must be in column 1.** ` :label x` is not a label; it is a normal
   line whose first token is `:label`, and it fails with `UnkownInstruction`.
2. **No comments.** `mov r1 1 # set r1` parses `mov` and ignores the extra
   tokens, so it happens to work, but `# comment` on its own is an unknown
   instruction line, and a `#` before a real instruction breaks it.
3. **No inline labels.** Use a separate `:label name` line.
4. **Quotes are not escapes.** `:string s "a\"b"` does not interpret `\"` as
   an escaped quote. The quote characters only toggle the tokenizer state and
   are retained, so the stored value is the literal text `a\"b` (backslash
   included).
5. **`:buff` quotes are not stripped.** `:buff b "1 2"` fails to parse `"1`
   and `2"` as numbers.
6. **Floats require a dot.** `1e3` is not a float in `PARAM`; it is an integer
   parse failure.
7. **`.5` is a symbol, not a float.** The dot-prefix rule runs first.
8. **`TARGET` is not `PARAM`.** `jmp r1` fails; use a literal, `:name`, `.name`,
   or hex.
9. **Directive names are literal.** `:string foo` creates `hash("foo")`;
   `:string .foo` creates `hash(".foo")` and will not match `.foo`.
10. **Labels point at `Pass`.** A label on a preprocessor line resolves to the
    `Pass` for that line, which is a no-op and then execution continues.

## 13. Formal language rules (scanner and processor)

### 13.1 What the scanner and processor are written in

| Component | Reference implementation | Ports |
| --- | --- | --- |
| Scanner | Rust: [`bedrock-rust/src/scanner.rs`](bedrock-rust/src/scanner.rs) | C#: [`csharp/Scanner.cs`](csharp/Scanner.cs); there is no Kotlin scanner |
| Processor (VM) | Rust: [`bedrock-rust/src/vm.rs`](bedrock-rust/src/vm.rs), plus `math.rs`, `memory.rs`, `control.rs` | C#: [`csharp/VM.cs`](csharp/VM.cs); Kotlin: [`kotlin/lib/src/main/kotlin/org/bedrockBytecode/engine/VM.kt`](kotlin/lib/src/main/kotlin/org/bedrockBytecode/engine/VM.kt) |
| Assembler | Rust: [`bedrock-rust/src/assembler.rs`](bedrock-rust/src/assembler.rs) | none |

The rest of this section describes the **input languages** of those
components, not their implementation languages, in the style of formal
languages and automata theory (FLAT): alphabet, lexical grammar, syntactic
grammar, recognizer, and Chomsky class. In the Rust source the processor's
in-memory input is a `Vec<Instruction>`; the bytecode form is produced by the
assembler and is not yet decoded by the VM.

### 13.2 Scanner language: `.bdt` source text

#### Alphabet and lexical elements

Let Σ be the set of Unicode scalar values that Rust `char` can hold. The CLI
first decodes the file as UTF-8 and then collects it into `Vec<char>`, so the
scanner itself works over scalar values, not bytes.

```text
WS    = { U+0020 space, U+0009 tab }
EOL   = "\n" | "\r" | "\r\n"
CHAR  = Σ \ { U+000A, U+000D }
BARE  = CHAR \ (WS ∪ { '"' })
```

A line is implicitly terminated by `EOL` or by end-of-file, so the last line
does not need a trailing line ending.

#### Tokenizer (finite-state transducer)

Tokenization is a two-state deterministic finite-state transducer. The state
is only the quote flag; the line-start flag, the preprocessor flag, and the
current token buffer are separate registers.

| Current state | Input | Action | Next state |
| --- | --- | --- | --- |
| outside quotes | `WS` | emit `cur` if non-empty, clear it | outside quotes |
| outside quotes | `"` | append `"` | inside quotes |
| outside quotes | any `BARE` | append | outside quotes |
| inside quotes | `WS` | append | inside quotes |
| inside quotes | `"` | append `"` | outside quotes |
| inside quotes | any `BARE` | append | inside quotes |
| either | `\n` or `\r` | emit `cur` if non-empty, clear it, end line | outside quotes |

`\r\n` is consumed as one line ending. Empty tokens are never emitted. A
newline always resets the quote state, so a quoted region cannot cross a line.

A token is therefore described by

```text
<token>      ::= <unit> { <unit> }
<unit>       ::= <bare> | <quoted>
<quoted>     ::= '"' { <qchar> } '"'      (* closed *)
               | '"' { <qchar> }          (* unclosed at end of line *)
<qchar>      ::= <bare> | " " | "\t"
<bare>       ::= ? any character other than space, tab, CR, LF, or '"' ? ;
```

Quotes are retained in the token and are not string delimiters. There is no
escape rule and no comment syntax.

#### Line grammar

```text
<file>      ::= { <line> } ;
<line>      ::= <blank> | <preproc> | <instr> ;
<blank>     ::= { <ws> } <eol> ;
<ws>        ::= " " | "\t" ;

<preproc>   ::= ':' { <ws> } <directive> { <ws>+ <token> } <eol>
              | ':' { <ws> } <eol> ;       (* ':' alone is a valid Pass line *)

<directive> ::= "string" <ws>+ <token> <ws>+ <token> { <ws>+ <token> }
              | "buff"   <ws>+ <token> <ws>+ <token> { <ws>+ <token> }
              | "label"  <ws>+ <token> { <ws>+ <token> } ;

<instr>     ::= { <ws> } <mnemonic> <args> { <ws>+ <token> } <eol> ;
```

`<preproc>` is only available when `:` is the literal first character of the
line (column 1). A leading space or tab makes the line an `<instr>` line
instead. `<blank>` covers both empty lines and whitespace-only lines. Extra
tokens after the operands an instruction declares are accepted and ignored,
which is why `<instr>` ends with `{ <ws>+ <token> }`.

The `directive` and `mnemonic` names are lowercase and case-sensitive. The
directive names are exactly `string`, `buff`, and `label`. The instruction
names are the table in section 7.1.

#### Operand grammar

```text
<REG>    ::= 'r' <decimal-u8>                    (* 0 ..= 255 *)

<PARAM>  ::= '.' <symbol>                        (1)
           | 'r' <decimal-u8>                    (2)
           | ( "0x" | "0X" ) <hex-u64>           (3)
           | <float-literal>                     (4)
           | <integer-literal> ;                 (5)

<TARGET> ::= ( ':' | '.' ) <symbol>              (1)
           | ( "0x" | "0X" ) <hex-u64>           (2)
           | <decimal-u64> ;                     (3)

<symbol> ::= ? the rest of the token after the prefix; may be empty ? ;
```

The terminal classes are:

```text
<decimal>         ::= <digit> { <digit> } ;
<digit>           ::= "0" | "1" | ... | "9" ;
<unsigned-dec>    ::= [ "+" ] <decimal> ;       (* Rust integer parse accepts '+' *)
<decimal-u8>      ::= <unsigned-dec> ;           (* value 0 ..= 255 *)
<decimal-u64>     ::= <unsigned-dec> ;           (* value 0 ..= 2^64 - 1 *)
<hex-u64>         ::= [ "+" ] <hex-digit> { <hex-digit> } ;
<hex-digit>       ::= <digit> | "a".."f" | "A".."F" ;
<integer-literal> ::= [ "+" | "-" ] <decimal> ;
<float-literal>   ::= ? any token containing "." that Rust's f64 parser accepts ? ;
```

`<float-literal>` is regular in form (sign, digits, one dot, optional exponent);
the "Rust accepts it" part is a parse check. A token starting with `.` reaches
the symbol rule first, and a token starting with `r` or `0x` commits before the
float rule. Hex digits after `0x`/`0X` may also start with `+`, because
`from_str_radix` accepts it.

The numbering is an **ordered choice**, matching the code in section 6. The
first matching prefix commits: `.5` is a symbol (rule 1), `r1.5` fails in the
register rule (rule 2) instead of becoming a float, `0x1.5` fails in the hex
rule (rule 3), and `1e3` never reaches the float rule because it has no dot.

`PARAM` accepts registers, symbols, hexadecimal, dotted floats, and signed or
unsigned decimal integers. `TARGET` accepts only symbols, hexadecimal, and
unsigned decimal. Integers are tried as `i64` first and then `u64`; floats are
stored as their IEEE-754 bit pattern.

Each mnemonic has a fixed operand signature:

| Signature | Mnemonics |
| --- | --- |
| `ε` (none) | `ret`, `halt` |
| `REG` | `pop` |
| `PARAM` | `free`, `pfree`, `push` |
| `TARGET` | `jmp`, `call` |
| `REG REG` | `itof`, `ftoi` |
| `REG PARAM` | `alloc`, `realloc`, `vlen`, `palloc`, `prealloc`, `pvlen`, `powner`, `add`, `sub`, `mult`, `div`, `mod`, `lshift`, `rshift`, `sqrt`, `fadd`, `fsub`, `fmult`, `fdiv`, `fmod`, `fsqrt`, `finv`, `not`, `mov` |
| `REG TARGET` | `jif`, `jnif`, `import` |
| `REG PARAM PARAM` | `read`, `write`, `check`, `readw`, `oread`, `writew`, `owrite`, `pcheck`, `pread`, `pwrite`, `preadw`, `pwritew`, `eq`, `neq`, `lt`, `gt`, `lte`, `gte`, `and`, `or`, `xor`, `feq`, `fneq`, `flt`, `fgt`, `flte`, `fgte` |
| `TARGET TARGET` | `ecall` |
| `TARGET PARAM` | `panic` |
| `TARGET PARAM PARAM` | `syscallh`, `syscall1` |
| `REG TARGET PARAM` | `assert` |

Formally, for a signature `σ1 σ2 ... σk`, the accepted line is

```text
<mnemonic> <ws>+ <σ1> <ws>+ <σ2> ... <ws>+ <σk> { <ws>+ <token> } <eol>
```

with the types above substituted for each `σi`.

#### Recognizer and Chomsky class

The quote-tracking part of the tokenizer is a two-state DFA; the line-start
and preprocessor flags add only a constant number of states, so the whole
lexer is still finite-state. The line parser is a finite dispatch on the
mnemonic followed by regular operand parsing. A file is a finite concatenation
of lines.

Therefore the **syntactic** source language is regular (type 3 in the Chomsky
hierarchy): there is no nesting, no balanced-delimiter rule, quotes toggle but
do not nest, and a label does not have to be declared before it is referenced.
The scanner keeps unbounded data (`instructions`, label map, blob map), but
that is storage, not a constraint on which strings belong to the language.

Value-range checks (`u8`, `u64`, `f64` parsing), duplicate VM IDs, unknown
mnemonics, and unknown directives are semantic predicates layered on top of
the grammar. They are deterministic checks performed by the scanner; they do
not make the language context-free.

### 13.3 Processor language: instruction stream and bytecode

The processor has two representations:

1. the in-memory `Vec<Instruction>` executed by `VM::run`, and
2. the serialized bytecode produced by `assembler::assemble` (the current VM
   does not decode it yet).

#### In-memory instruction language

```text
<Program>     ::= <Instruction>*
<Instruction> ::= Pass
                | Read(<Reg>, <Param>, <Param>)
                | ...
                | Assert(<Reg>, <Value>, <Param>)
<Reg>         ::= u8                              (* 0 ..= 255 *)
<Param>       ::= Reg(<Reg>) | Value(u64)
<Value>       ::= u64
```

The constructor argument patterns are:

| Pattern | Instructions |
| --- | --- |
| `()` | `Pass`, `Ret`, `Halt` |
| `(Reg)` | `Pop` |
| `(Param)` | `Free`, `Pfree`, `Push` |
| `(Value)` | `Jmp`, `Call` |
| `(Reg, Reg)` | `Itof`, `Ftoi` |
| `(Reg, Param)` | `Alloc`, `Realloc`, `Vlen`, `Palloc`, `Prealloc`, `Pvlen`, `Powner`, `Add`, `Sub`, `Mult`, `Div`, `Mod`, `Lshift`, `Rshift`, `Sqrt`, `Fadd`, `Fsub`, `Fmult`, `Fdiv`, `Fmod`, `Fsqrt`, `Finv`, `Not`, `Mov` |
| `(Reg, Value)` | `Jif`, `Jnif`, `Import` |
| `(Reg, Param, Param)` | `Read`, `Write`, `Check`, `ReadW`, `WriteW`, `Pcheck`, `Pread`, `Pwrite`, `PreadW`, `PwriteW`, `Eq`, `Neq`, `Lt`, `Gt`, `Lte`, `Gte`, `And`, `Or`, `Xor`, `Feq`, `Fneq`, `Flt`, `Fgt`, `Flte`, `Fgte` |
| `(Value, Value)` | `Ecall` |
| `(Value, Param)` | `Panic` |
| `(Value, Param, Param)` | `SyscallH`, `Syscall1` |
| `(Reg, Value, Param)` | `Assert` |

`InstrParam::Register` is a parameter that is read from `reg[n]` at execution
time. `InstrParam::Value` is an immediate 64-bit value. Fixed `Reg` and
`Value` fields are not `InstrParam` values; they are stored directly.

#### Serialized bytecode grammar

All integers are little-endian. `version` is an `i32`; the remaining sizes are
`u64`.

```text
<bytecode>            ::= <version> <label-count> <label>* <stream-length> <stream>
<version>             ::= i32 (4 bytes)
<label-count>         ::= u64 (8 bytes)
<label>               ::= <hash> <offset>
<hash>                ::= u64 (8 bytes)
<offset>              ::= u64 (8 bytes)   (* byte offset into <stream> *)
<stream-length>       ::= u64 (8 bytes)   (* bytes after this field *)
<stream>              ::= <encoded-instruction>*

<encoded-instruction> ::= <opcode> <descriptor>* <operand>*
<opcode>              ::= u8
<descriptor>          ::= 1 | 8 | 16 | 32
```

The descriptor list is fixed by the opcode (`Instruction::param_opcode()` in
section 7.2):

| Descriptor | Meaning |
| --- | --- |
| `1` | The next one byte is a fixed register operand. |
| `8` | The next eight bytes are a fixed `u64` operand. |
| `16` | The next one byte is a register parameter. |
| `32` | The next eight bytes are a value parameter. |

Operands follow their descriptors in the same order. Labels in the bytecode
are keyed by hash and hold **byte offsets** into the instruction stream; this
differs from the scanner's label map, which holds instruction indices. Labels
are sorted by hash before writing so the output is deterministic.

Example: `mov r1 42` followed by `halt` encodes as

```text
101, 1, 32, 1, 42, 0, 0, 0, 0, 0, 0, 0, 111
 |   |  |   |  +---------------------+  |
 |   |  |   |        value 42          halt opcode
 |   |  |   r1
 |   |  value descriptor (32)
 |   fixed register descriptor (1)
 mov opcode
```

The instruction stream, once its instruction boundaries are known, is a
regular language over bytes. The container is length-prefixed, so the raw
byte-level format is recognized by a deterministic linear parser that honours
the counts rather than by a context-free grammar in the strict Chomsky sense.

#### Execution rules

A processor configuration is

```text
(pc, reg[256], vi_ram, stack, call_stack, state, global)
```

The run loop repeatedly fetches `program[pc]`, increments `pc`, and dispatches,
while `pc < |program|` and the state is `Running`.

| Rule | Effect |
| --- | --- |
| `Pass` | No effect. |
| `Jmp(h)` | `pc = labels[h]`; missing hash is `InvalidJumpHash`. |
| `Jif(r, h)` | If `reg[r] == 1`, `pc = labels[h]`; otherwise continue. |
| `Jnif(r, h)` | If `reg[r] != 1`, `pc = labels[h]`; otherwise continue. |
| `Call(h)` | Push the next `pc`, then `pc = labels[h]`. |
| `Ret` | Pop `pc`; an empty call stack is `EmptyCallStack`. |
| `Halt` | `state = Halted`; the run loop stops. |
| `Panic(code, msg)` | `state = Panicked(code, message)`. |
| `Assert(r, code, msg)` | If `reg[r] == 0`, `state = Panicked(code, message)`. |
| `Ecall` / `Import` | `RuntimeError::UnsupportedInstruction`. |
| Any runtime error | `state = Faulted(error)`. |

Additional semantic rules:

- `jif` and `jnif` test exactly `1`, not general non-zero. A boolean is the
  literal value `1` or `0`.
- Integer `add`, `sub`, and `mult` wrap modulo 2^64. `div` and `mod` by zero
  fault. `lshift` and `rshift` by 64 or more produce `0`.
- Float instructions interpret the 64-bit register value as an IEEE-754 `f64`
  bit pattern.
- Memory accesses are bounds-checked. Local and global allocations are capped
  at 16 MiB (`MAX_ALLOC_SIZE`). The data stack and call stack are capped at
  `0x10000` entries.
- `panic` and `assert` read their message from `vi_ram` when the message
  parameter is non-zero; an unknown handle produces a placeholder message.
- `check` and `pcheck` store `1` when `offset < len` (one-byte availability),
  not when an eight-byte word would fit.

### 13.4 Side-by-side summary

| Aspect | Scanner language | Processor language |
| --- | --- | --- |
| Input | `.bdt` text | `Vec<Instruction>`; optionally serialized bytecode |
| Alphabet | Unicode scalar values | instruction constructors / bytes |
| Unit | line | instruction |
| Recognizer | finite-state lexer plus finite mnemonic dispatch | typed constructor list; length-framed byte parser |
| Chomsky class | regular (type 3) syntax | regular instruction stream; length-framed container |
| Extension point | `:string`, `:buff`, `:label` | opcode table and `param_opcode()` |
| Symbol identity | FNV-1a hash of a name | label hash / symbol `u64` |
| Label value | instruction index | byte offset in the serialized stream |
