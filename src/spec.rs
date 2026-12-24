//! Host-side contract shared by the build script and JNI registration.

use crate::{dex, validate_classes, validate_methods, Error, Method};

/// Description of one generated class implementing one Android/Java interface.
///
/// This checks the accepted descriptor syntax, not whether the named interface
/// is available or whether the Android version implements every method.
#[derive(Debug, Clone, Copy)]
pub struct InterfaceSpec<'a> {
    class: &'a str,
    interface: &'a str,
    methods: &'a [Method<'a>],
}

impl<'a> InterfaceSpec<'a> {
    /// Keep the same declaration in both the build-time and runtime consumer.
    pub const fn new(class: &'a str, interface: &'a str, methods: &'a [Method<'a>]) -> Self {
        Self {
            class,
            interface,
            methods,
        }
    }

    pub fn validate(&self) -> Result<(), Error> {
        validate_classes(self.class, self.interface)?;
        if self.class == "Ljava/lang/Object;" || self.interface == "Ljava/lang/Object;" {
            return Err(Error::InvalidClass);
        }
        validate_methods(self.methods)
    }

    pub fn emit_dex(&self) -> Result<Vec<u8>, Error> {
        self.validate()?;
        Ok(dex::native_class(self.class, self.interface, self.methods))
    }

    /// Native instance methods in declaration order.
    pub fn methods(&self) -> &'a [Method<'a>] {
        self.methods
    }

    /// Binary class name for ClassLoader.loadClass, not a DEX descriptor.
    pub fn binary_name(&self) -> Result<String, Error> {
        self.validate()?;
        Ok(self.validated_binary_name())
    }

    pub(crate) fn validated_binary_name(&self) -> String {
        self.class[1..self.class.len() - 1].replace('/', ".")
    }
}

impl Method<'_> {
    /// Derive the JNI signature from the same descriptors used in DEX.
    pub fn jni_signature(&self) -> Result<String, Error> {
        validate_methods(std::slice::from_ref(self))?;
        Ok(self.validated_signature())
    }

    pub(crate) fn validated_signature(&self) -> String {
        let mut out = String::with_capacity(
            2 + self.ret.len() + self.params.iter().map(|p| p.len()).sum::<usize>(),
        );
        out.push('(');
        for p in self.params {
            out.push_str(p);
        }
        out.push(')');
        out.push_str(self.ret);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_binary_name_and_jni_descriptor() {
        let m = Method {
            name: "update",
            params: &["I", "[[J", "[Ljava/lang/String;"],
            ret: "Ljava/lang/Object;",
        };
        assert_eq!(
            m.jni_signature().unwrap(),
            "(I[[J[Ljava/lang/String;)Ljava/lang/Object;"
        );
        let methods = [m];
        let spec = InterfaceSpec::new(
            "Ldev/lutinrs/Demo$Receiver;",
            "Ljava/lang/Runnable;",
            &methods,
        );
        assert_eq!(spec.binary_name().unwrap(), "dev.lutinrs.Demo$Receiver");
        assert!(spec.emit_dex().unwrap().starts_with(b"dex\n"));
    }

    #[test]
    fn invalid_descriptors_are_rejected_before_conversion() {
        let m = Method {
            name: "invalid",
            params: &["V"],
            ret: "V",
        };
        assert_eq!(m.jni_signature(), Err(Error::InvalidDescriptor));
        let spec = InterfaceSpec::new("", "Ljava/lang/Runnable;", &[]);
        assert_eq!(spec.binary_name(), Err(Error::InvalidClass));
        assert_eq!(spec.emit_dex(), Err(Error::InvalidClass));
    }
}
