pub mod analyze;
pub mod codegen;
pub mod lexer;
pub mod parser;

use crate::vm::bytecode::BytecodeParser;

pub fn compile(source: &str) -> Result<Vec<u8>, String> {
    let program = parser::parse(source)?;
    let funcs = analyze::analyze(&program)?;
    let instrs = codegen::generate(&program, &funcs)?;
    Ok(BytecodeParser::encode(&instrs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Address;
    use crate::state::State;
    use crate::vm::host::HostContext;
    use crate::vm::interpreter::Interpreter;
    use crate::vm::{execute_contract, VmContext};

    const CONTRACT: &str = "0000000000000000000000000000000000000001";
    const CALLER: &str = "0000000000000000000000000000000000000002";

    fn deploy(source: &str) -> State {
        let bytecode = compile(source).unwrap();
        let mut state = State::new();
        let addr = Address::from_hex(CONTRACT).unwrap();
        state.set_code(&addr, &bytecode);
        state
    }

    fn call_num(state: &mut State, method: &str, args: &[&[u8]]) -> Result<u64, String> {
        let contract = Address::from_hex(CONTRACT).unwrap();
        let caller = Address::from_hex(CALLER).unwrap();
        let arg_vecs: Vec<Vec<u8>> = args.iter().map(|a| a.to_vec()).collect();
        let result = execute_contract(&contract, &caller, method, &arg_vecs, state, 1_000_000)
            .map_err(|e| e.to_string())?;
        Ok(u64::from_le_bytes(result.data[..8].try_into().unwrap()))
    }

    fn call_interp(
        state: &mut State,
        bytecode: &[u8],
        method: &str,
        args: &[&[u8]],
    ) -> Result<Interpreter, String> {
        let contract = Address::from_hex(CONTRACT).unwrap();
        let caller = Address::from_hex(CALLER).unwrap();
        let arg_vecs: Vec<Vec<u8>> = args.iter().map(|a| a.to_vec()).collect();
        let context = VmContext {
            contract_address: contract,
            caller,
            value: 0,
            gas_limit: 1_000_000,
            call_depth: 0,
        };
        let mut interp = Interpreter::new(context);
        interp.set_entry_point(method, &arg_vecs);
        let mut host = HostContext::new(state);
        interp
            .execute(bytecode, &mut host)
            .map_err(|e| e.to_string())?;
        Ok(interp)
    }

    fn string_return(interp: &Interpreter) -> Vec<u8> {
        let offset = interp.registers()[15] as usize;
        let len = u64::from_le_bytes(interp.memory_data()[offset..offset + 8].try_into().unwrap())
            as usize;
        interp.memory_data()[offset + 8..offset + 8 + len].to_vec()
    }

    #[test]
    fn test_counter_lifecycle() {
        let source = r#"
function increment()
    local c = tonumber(storage.get("count"))
    c = c + 1
    storage.set("count", c)
    emit("incremented", c)
end
function get()
    return tonumber(storage.get("count"))
end
"#;
        let mut state = deploy(source);
        assert_eq!(call_num(&mut state, "increment", &[]).unwrap(), 0);
        assert_eq!(call_num(&mut state, "increment", &[]).unwrap(), 0);
        assert_eq!(call_num(&mut state, "get", &[]).unwrap(), 2);
    }

    #[test]
    fn test_key_value_string_roundtrip_via_interpreter() {
        let source = r#"
function set(k, v)
    storage.set(k, v)
end
function get(k)
    return storage.get(k)
end
"#;
        let bytecode = compile(source).unwrap();
        let mut state = State::new();
        let contract = Address::from_hex(CONTRACT).unwrap();
        state.set_code(&contract, &bytecode);

        call_interp(&mut state, &bytecode, "set", &[b"key1", b"hello"]).unwrap();
        assert_eq!(
            state.get_storage(&contract, b"key1"),
            Some(&b"hello".to_vec())
        );

        let interp = call_interp(&mut state, &bytecode, "get", &[b"key1"]).unwrap();
        assert_eq!(string_return(&interp), b"hello");
    }

    #[test]
    fn test_unknown_method_reverts() {
        let source = "function ping() return 1 end";
        let mut state = deploy(source);
        assert!(call_num(&mut state, "nope", &[]).is_err());
    }

    #[test]
    fn test_assert_reverts() {
        let source = r#"
function guarded(x)
    local n = tonumber(x)
    assert(n > 0, "must be positive")
    return n
end
"#;
        let mut state = deploy(source);
        assert_eq!(
            call_num(&mut state, "guarded", &[&5u64.to_le_bytes()]).unwrap(),
            5
        );
        assert!(call_num(&mut state, "guarded", &[&0u64.to_le_bytes()]).is_err());
    }

    #[test]
    fn test_internal_function() {
        let source = r#"
local function double(n)
    return n * 2
end
function run(x)
    return double(tonumber(x))
end
"#;
        let mut state = deploy(source);
        assert_eq!(
            call_num(&mut state, "run", &[&21u64.to_le_bytes()]).unwrap(),
            42
        );
    }

    #[test]
    fn test_emit_event() {
        let source = r#"
function log()
    emit("transfer", 7, "hello")
end
"#;
        let bytecode = compile(source).unwrap();
        let mut state = State::new();
        let contract = Address::from_hex(CONTRACT).unwrap();
        state.set_code(&contract, &bytecode);
        let caller = Address::from_hex(CALLER).unwrap();
        let context = VmContext {
            contract_address: contract,
            caller,
            value: 0,
            gas_limit: 1_000_000,
            call_depth: 0,
        };
        let mut interp = Interpreter::new(context);
        interp.set_entry_point("log", &[]);
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(host.events.len(), 1);
        let ev = &host.events[0];
        // event payload = [ref "transfer"][ref num 7][ref "hello"]
        assert_eq!(&ev[..8], &(8u64).to_le_bytes());
        assert_eq!(&ev[8..16], b"transfer");
        assert_eq!(&ev[16..24], &(8u64).to_le_bytes());
        assert_eq!(&ev[24..32], &7u64.to_le_bytes());
        assert_eq!(&ev[32..40], &(5u64).to_le_bytes());
        assert_eq!(&ev[40..45], b"hello");
    }

    #[test]
    fn test_loop_and_concat() {
        let source = r#"
function sum_up(n)
    local total = 0
    for i = 1, tonumber(n) do
        total = total + i
    end
    return total
end
function greet(name)
    return "hi " .. name
end
"#;
        let mut state = deploy(source);
        assert_eq!(
            call_num(&mut state, "sum_up", &[&5u64.to_le_bytes()]).unwrap(),
            15
        );

        let bytecode = state
            .get_code(&Address::from_hex(CONTRACT).unwrap())
            .cloned()
            .unwrap();
        let interp = call_interp(&mut state, &bytecode, "greet", &[b"minara"]).unwrap();
        assert_eq!(string_return(&interp), b"hi minara");
    }

    #[test]
    fn test_tonumber_decimal_parsing() {
        let source = r#"
function parse_arg(x)
    return tonumber(x)
end
function add(a, b)
    return tonumber(a) + tonumber(b)
end
"#;
        let mut state = deploy(source);
        assert_eq!(
            call_num(&mut state, "parse_arg", &[b"1000"]).unwrap(),
            1000,
            "parse '1000'"
        );
        assert_eq!(
            call_num(&mut state, "parse_arg", &[b"0"]).unwrap(),
            0,
            "parse '0'"
        );
        assert_eq!(
            call_num(&mut state, "parse_arg", &[b"42"]).unwrap(),
            42,
            "parse '42'"
        );
        assert_eq!(
            call_num(&mut state, "parse_arg", &[b"abc"]).unwrap(),
            0,
            "parse 'abc'"
        );
        assert_eq!(
            call_num(&mut state, "add", &[b"100", b"23"]).unwrap(),
            123,
            "add 100+23"
        );
    }

    #[test]
    fn test_blake3_and_chain() {
        let source = r#"
function hash_it()
    return crypto.blake3("data")
end
function who()
    return chain.sender()
end
"#;
        let mut state = deploy(source);
        let digest = blake3::hash(b"data");
        let expected = u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap());
        assert_eq!(call_num(&mut state, "hash_it", &[]).unwrap(), expected);
        assert!(call_num(&mut state, "who", &[]).is_ok());
    }
}
