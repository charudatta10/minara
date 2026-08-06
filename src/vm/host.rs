use crate::crypto::Address;
use crate::state::State;

pub struct HostContext<'a> {
    state: &'a mut State,
    pub events: Vec<Vec<u8>>,
}

impl<'a> HostContext<'a> {
    pub fn new(state: &'a mut State) -> Self {
        HostContext {
            state,
            events: Vec::new(),
        }
    }

    pub fn sload(
        &mut self,
        address: &Address,
        key: &[u8],
        default: impl FnOnce(&[u8]) -> Vec<u8>,
    ) -> Vec<u8> {
        match self.state.get_storage(address, key) {
            Some(val) => val.clone(),
            None => {
                let val = default(key);
                self.state.set_storage(address, key, val.clone());
                val
            }
        }
    }

    pub fn sstore(&mut self, address: &Address, key: &[u8], value: Vec<u8>) {
        self.state.set_storage(address, key, value);
    }

    pub fn sdelete(&mut self, address: &Address, key: &[u8]) {
        self.state.delete_storage(address, key);
    }

    pub fn balance(&self, address: &Address) -> u64 {
        self.state.get_balance(address)
    }

    pub fn transfer(&mut self, from: &Address, to: &Address, amount: u64) -> bool {
        let from_balance = self.state.get_balance(from);
        if from_balance < amount {
            return false;
        }
        self.state.set_balance(from, from_balance - amount);
        let to_balance = self.state.get_balance(to);
        self.state.set_balance(to, to_balance + amount);
        true
    }

    pub fn emit_event(&mut self, data: Vec<u8>) {
        self.events.push(data);
    }

    pub fn state(&self) -> &State {
        self.state
    }

    pub fn state_mut(&mut self) -> &mut State {
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Address;

    #[test]
    fn test_host_transfer() {
        let mut state = State::new();
        let from = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let to = Address::from_hex("0000000000000000000000000000000000000002").unwrap();
        state.set_balance(&from, 1000);

        let mut host = HostContext::new(&mut state);
        assert!(host.transfer(&from, &to, 500));
        assert_eq!(host.balance(&from), 500);
        assert_eq!(host.balance(&to), 500);
    }

    #[test]
    fn test_host_transfer_insufficient() {
        let mut state = State::new();
        let from = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let to = Address::from_hex("0000000000000000000000000000000000000002").unwrap();
        state.set_balance(&from, 100);

        let mut host = HostContext::new(&mut state);
        assert!(!host.transfer(&from, &to, 500));
        assert_eq!(host.balance(&from), 100);
        assert_eq!(host.balance(&to), 0);
    }

    #[test]
    fn test_host_emit_event() {
        let mut state = State::new();
        let mut host = HostContext::new(&mut state);
        host.emit_event(vec![1, 2, 3]);
        assert_eq!(host.events.len(), 1);
        assert_eq!(host.events[0], vec![1, 2, 3]);
    }
}
