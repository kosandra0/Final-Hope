//! Seals the identity key with a non-exportable Android Keystore key, through
//! `KeyVault.kt`. The sealed file is useless on any other device or app.

use finalhope_identity::{IdentityError, KeyProtector};
use jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JByteArray, JValue},
};
use zeroize::Zeroizing;

use crate::android::with_class;

pub struct Protector;

impl KeyProtector for Protector {
    fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
        run("protect", secret).map(|sealed| sealed.to_vec())
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
        run("unprotect", sealed)
    }
}

fn run(method: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
    with_class("KeyVault", |env, _, class| {
        let input = env.byte_array_from_slice(data)?;
        let output = env
            .call_static_method(class, method, "([B)[B", &[JValue::Object(&input)])?
            .l()?;
        wipe(env, &input, data.len())?;
        if output.is_null() {
            return Ok(None);
        }
        let output = JByteArray::from(output);
        let bytes = Zeroizing::new(env.convert_byte_array(&output)?);
        wipe(env, &output, bytes.len())?;
        Ok(Some(bytes))
    })
    .ok()
    .flatten()
    .ok_or(IdentityError::Protection)
}

/// Clears our copy in Java memory. Android may still hold copies of its own.
fn wipe(env: &mut JNIEnv, array: &JByteArray, length: usize) -> JniResult<()> {
    env.set_byte_array_region(array, 0, &vec![0; length])
}
