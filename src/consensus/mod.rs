use crate::crypto::signatures::{PublicKey, SecretKey};
use crate::crypto::Address;

#[derive(Debug, Clone)]
pub struct ValidatorSet {
    validators: Vec<Address>,
    secret: Option<SecretKey>,
}

impl ValidatorSet {
    pub fn new(validators: Vec<Address>, secret: Option<SecretKey>) -> Self {
        ValidatorSet { validators, secret }
    }

    pub fn is_validator(&self, address: &Address) -> bool {
        self.validators.contains(address)
    }

    pub fn select_proposer(&self, height: u64, timestamp: u64) -> Option<Address> {
        if self.validators.is_empty() {
            return None;
        }
        let seed = height
            .wrapping_mul(31)
            .wrapping_add(timestamp.wrapping_mul(17));
        let index = (seed as usize) % self.validators.len();
        Some(self.validators[index])
    }

    pub fn add_validator(&mut self, address: Address) {
        if !self.validators.contains(&address) {
            self.validators.push(address);
            self.validators.sort();
        }
    }

    pub fn remove_validator(&mut self, address: &Address) {
        self.validators.retain(|v| v != address);
    }

    pub fn validators(&self) -> &[Address] {
        &self.validators
    }

    pub fn secret(&self) -> Option<&SecretKey> {
        self.secret.as_ref()
    }

    pub fn public_key(&self) -> Option<PublicKey> {
        self.secret.as_ref().map(|s| s.public_key())
    }
}

pub struct Consensus {
    validator_set: ValidatorSet,
    block_interval: u64,
}

impl Consensus {
    pub fn new(validator_set: ValidatorSet, block_interval: u64) -> Self {
        Consensus {
            validator_set,
            block_interval,
        }
    }

    pub fn should_produce_block(&self, height: u64, timestamp: u64) -> bool {
        if let Some(secret) = self.validator_set.secret() {
            let my_addr = Address::from_public_key(&secret.public_key());
            if let Some(proposer) = self.validator_set.select_proposer(height, timestamp) {
                return proposer == my_addr;
            }
        }
        false
    }

    pub fn validate_block_proposal(
        &self,
        block: &crate::blockchain::block::Block,
    ) -> Result<(), String> {
        if !self.validator_set.is_validator(&block.header.validator) {
            return Err("Block validator not in validator set".into());
        }

        if let Some(expected) = self
            .validator_set
            .select_proposer(block.header.height, block.header.timestamp)
        {
            if block.header.validator != expected {
                return Err("Invalid proposer for this height/timestamp".into());
            }
        }

        Ok(())
    }

    pub fn validator_set(&self) -> &ValidatorSet {
        &self.validator_set
    }
}

pub fn create_genesis_validators() -> (Vec<Address>, SecretKey) {
    let secret = SecretKey::generate();
    let addr = Address::from_public_key(&secret.public_key());
    (vec![addr], secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validator_set() {
        let addr1 = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let addr2 = Address::from_hex("0000000000000000000000000000000000000002").unwrap();

        let mut vs = ValidatorSet::new(vec![addr1], None);
        assert!(vs.is_validator(&addr1));
        assert!(!vs.is_validator(&addr2));

        vs.add_validator(addr2);
        assert!(vs.is_validator(&addr2));

        vs.remove_validator(&addr1);
        assert!(!vs.is_validator(&addr1));
        assert!(vs.is_validator(&addr2));
    }

    #[test]
    fn test_proposer_selection_deterministic() {
        let addr1 = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let addr2 = Address::from_hex("0000000000000000000000000000000000000002").unwrap();
        let vs = ValidatorSet::new(vec![addr1, addr2], None);

        let p1 = vs.select_proposer(1, 1000).unwrap();
        let p2 = vs.select_proposer(1, 1000).unwrap();
        assert_eq!(p1, p2);
    }

    #[test]
    fn test_proposer_rotation() {
        let addr1 = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let addr2 = Address::from_hex("0000000000000000000000000000000000000002").unwrap();
        let vs = ValidatorSet::new(vec![addr1, addr2], None);

        let mut proposers = Vec::new();
        for h in 0..100 {
            let p = vs.select_proposer(h, 1000).unwrap();
            proposers.push(p);
        }
        assert!(proposers.contains(&addr1));
        assert!(proposers.contains(&addr2));
    }

    #[test]
    fn test_consensus_should_produce() {
        let secret = SecretKey::generate();
        let addr = Address::from_public_key(&secret.public_key());
        let vs = ValidatorSet::new(vec![addr], Some(secret));
        let consensus = Consensus::new(vs, 6);

        let my_addr = consensus
            .validator_set()
            .secret()
            .map(|s| Address::from_public_key(&s.public_key()))
            .unwrap();
        let proposer = consensus.validator_set().select_proposer(1, 1000).unwrap();
        assert_eq!(proposer == my_addr, consensus.should_produce_block(1, 1000));
    }
}
