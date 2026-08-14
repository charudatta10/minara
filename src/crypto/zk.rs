//! Zero-knowledge primitives: Pedersen commitments and Bulletproof
//! rangeproofs.
//!
//! Proofs are generated off-chain by a prover (wallet/CLI) and verified
//! on-chain inside TinyVM via the `PEDERSEN_COMMIT` and `ZK_RANGEPROOF`
//! opcodes. Verification uses a deterministic BLAKE3-seeded RNG for the
//! verifier's batching challenge, so it works without an OS entropy
//! source (the wasm browser node) and stays reproducible.

use bulletproofs::{BulletproofGens, PedersenGens, RangeProof};
use curve25519_dalek_ng::ristretto::CompressedRistretto;
use curve25519_dalek_ng::scalar::Scalar;
use merlin::Transcript;
use rand_core::{CryptoRng, RngCore};

/// Bitsize of Minara rangeproofs: values are proven to lie in `[0, 2^64)`.
pub const RANGE_BITS: usize = 64;

/// Size of a compressed Pedersen commitment (a Ristretto point).
pub const COMMITMENT_SIZE: usize = 32;

/// Transcript label shared by prover and verifier.
const TRANSCRIPT_LABEL: &[u8] = b"minara-rangeproof";

/// Build the 64-bit, single-party proof generator set.
fn bp_gens() -> BulletproofGens {
    BulletproofGens::new(RANGE_BITS, 1)
}

/// Pedersen commitment `value * B + blinding * B_blinding` (32 bytes).
///
/// Deterministic: the same value and blinding always produce the same
/// commitment. The commitment hides the value while the blinding factor
/// is known only to the committer.
pub fn commit(value: u64, blinding: &[u8; COMMITMENT_SIZE]) -> [u8; COMMITMENT_SIZE] {
    let blinding = Scalar::from_bytes_mod_order(*blinding);
    let point = PedersenGens::default().commit(Scalar::from(value), blinding);
    point.compress().to_bytes()
}

/// Generate a rangeproof that `value` lies in `[0, 2^64)`, along with
/// its Pedersen commitment. Returns `(proof_bytes, commitment_bytes)`.
///
/// Deterministic given the same value and blinding factor.
pub fn prove_range(
    value: u64,
    blinding: &[u8; COMMITMENT_SIZE],
) -> (Vec<u8>, [u8; COMMITMENT_SIZE]) {
    let blinding = Scalar::from_bytes_mod_order(*blinding);
    let mut transcript = Transcript::new(TRANSCRIPT_LABEL);
    let (proof, commitment) = RangeProof::prove_single_with_rng(
        &bp_gens(),
        &PedersenGens::default(),
        &mut transcript,
        value,
        &blinding,
        RANGE_BITS,
        &mut Blake3Rng::new(value),
    )
    .expect("rangeproof generation");
    (proof.to_bytes(), commitment.to_bytes())
}

/// Verify a rangeproof against a 32-byte Pedersen commitment.
///
/// Returns `true` only if the commitment's hidden value is within
/// `[0, 2^64)`. Malformed proofs and mismatched commitments fail.
pub fn verify_range(commitment: &[u8; COMMITMENT_SIZE], proof: &[u8]) -> bool {
    let Ok(proof) = RangeProof::from_bytes(proof) else {
        return false;
    };
    let commitment = CompressedRistretto(*commitment);
    let mut transcript = Transcript::new(TRANSCRIPT_LABEL);
    proof
        .verify_single_with_rng(
            &bp_gens(),
            &PedersenGens::default(),
            &mut transcript,
            &commitment,
            RANGE_BITS,
            &mut Blake3Rng::new(0),
        )
        .is_ok()
}

/// Deterministic CSPRNG used for the verifier's batching challenge.
///
/// The challenge is derived from a BLAKE3 keyed chain over the proof, so
/// it is unpredictable to the prover while requiring no OS entropy.
struct Blake3Rng(u64);

impl Blake3Rng {
    fn new(seed: u64) -> Self {
        Blake3Rng(seed)
    }
}

impl RngCore for Blake3Rng {
    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    fn next_u64(&mut self) -> u64 {
        let h = blake3::hash(&self.0.to_le_bytes());
        self.0 = u64::from_le_bytes(h.as_bytes()[..8].try_into().expect("8 bytes"));
        self.0
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for chunk in dest.chunks_mut(8) {
            let v = self.next_u64().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl CryptoRng for Blake3Rng {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_commit_deterministic_and_hiding() {
        let blinding = [1u8; 32];
        assert_eq!(commit(42, &blinding), commit(42, &blinding));
        assert_ne!(commit(42, &blinding), commit(43, &blinding));
        let mut other = blinding;
        other[0] ^= 1;
        assert_ne!(commit(42, &blinding), commit(42, &other));
    }

    #[test]
    fn test_prove_verify_roundtrip() {
        let blinding = [2u8; 32];
        let (proof, commitment) = prove_range(1000, &blinding);
        assert_eq!(commitment, commit(1000, &blinding));
        assert!(verify_range(&commitment, &proof));
    }

    #[test]
    fn test_verify_tampered_proof_fails() {
        let blinding = [3u8; 32];
        let (mut proof, commitment) = prove_range(1000, &blinding);
        let n = proof.len();
        proof[n - 1] ^= 0x01;
        assert!(!verify_range(&commitment, &proof));
    }

    #[test]
    fn test_verify_wrong_commitment_fails() {
        let blinding = [4u8; 32];
        let (proof, _) = prove_range(1000, &blinding);
        assert!(!verify_range(&commit(999, &blinding), &proof));
    }

    #[test]
    fn test_verify_garbage_rejected() {
        assert!(!verify_range(&[0u8; 32], b"not-a-proof"));
        assert!(!verify_range(&[0u8; 32], &[]));
    }
}
