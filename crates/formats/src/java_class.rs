//! Shared class-file reader with unchanged application errors.
use crate::FormatError;
pub use craft_java_class::{
    AccessKind, ClassFile, Code, Const, ExceptionEntry, InnerClass, Member, Ref, Reference, Version, access_flags, field_type, internal_to_dotted, is_class,
    method_params, references,
};
pub fn parse(data: &[u8]) -> Result<ClassFile, FormatError> {
    let mut class = craft_java_class::parse(data).map_err(|error| match error {
        craft_java_class::JavaClassError::Truncated(message) => FormatError::Truncated(message),
        craft_java_class::JavaClassError::Malformed(message) => FormatError::Malformed(message),
        craft_java_class::JavaClassError::Unsupported(message) => FormatError::Unsupported(message),
    })?;
    for member in class.methods.iter_mut().chain(class.fields.iter_mut()) {
        member.exceptions = member.exceptions.iter().map(|s| internal_to_dotted(s)).collect();
        if let Some(code) = &mut member.code {
            for entry in code.exceptions.iter_mut() {
                if let Some(catch_type) = &mut entry.catch_type {
                    *catch_type = internal_to_dotted(catch_type);
                }
            }
        }
    }
    Ok(class)
}
#[cfg(test)]
#[path = "java_class_legacy.rs"]
mod legacy;
#[cfg(test)]
mod parity {
    use super::*;
    /// What the shared reader says of `class`, without what the old reader could not say: that the class itself is
    /// deprecated or synthetic, and that the attributes of a field, a method or its code are cut off.
    fn as_the_old_reader_said(class: &ClassFile) -> String {
        let mut class = class.clone();
        class.warnings.retain(|w| !["field", "method", "Code"].iter().any(|what| *w == format!("{what} attribute table ended early")));
        // No sample has either attribute, so both are false.
        let said = format!("{class:?}");
        let old = said.replacen(", deprecated: false, synthetic_attr: false, pool: ", ", pool: ", 1);
        assert_ne!(said, old, "the class says whether it is deprecated or synthetic");
        old
    }
    /// What the old decoder makes of `code`, as the shared one says it: a reserved opcode (0xca and up, which no class
    /// file may hold) ends the decoding, where it was an instruction of one byte.
    fn decoded(code: &[u8]) -> (Vec<crate::java_ops::legacy::Insn>, bool) {
        let (mut insns, mut complete) = crate::java_ops::legacy::decode(code, 1024);
        if let Some(reserved) = insns.iter().position(|insn| insn.opcode >= 0xca) {
            insns.truncate(reserved);
            complete = false;
        }
        (insns, complete)
    }
    /// `class` with the code of each method cut before its first reserved opcode, and whether any was cut.
    fn cut_at_reserved(class: &legacy::ClassFile) -> (legacy::ClassFile, bool) {
        let mut class = class.clone();
        let mut any = false;
        for code in class.methods.iter_mut().filter_map(|method| method.code.as_mut()) {
            let (insns, _) = crate::java_ops::legacy::decode(&code.bytecode, usize::MAX);
            if let Some(reserved) = insns.iter().find(|insn| insn.opcode >= 0xca) {
                code.bytecode.truncate(reserved.pc as usize);
                any = true;
            }
        }
        (class, any)
    }
    #[test]
    fn shared_class_reports_errors_and_opcodes_match() {
        let data = craft_anything_testkit::java::hello_class();
        let mut samples = craft_anything_testkit::mutations(&data);
        samples.push(data);
        for data in samples {
            assert_eq!(is_class(&data), legacy::is_class(&data));
            match (legacy::parse(&data), parse(&data)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(format!("{a:?}"), as_the_old_reader_said(&b));
                    assert_eq!(a.access, b.access);
                    assert_eq!(a.signature, b.signature);
                    assert_eq!(a.annotations, b.annotations);
                    assert_eq!(serde_json::to_value(&a.inner_classes).unwrap(), serde_json::to_value(&b.inner_classes).unwrap());
                    for index in 0..a.pool.len() {
                        assert_eq!(a.name_and_type_of_indy(index as u16), b.name_and_type_of_indy(index as u16));
                    }
                    assert_eq!(legacy::access_flags(a.access, legacy::AccessKind::Field), access_flags(b.access, AccessKind::Field));
                    assert_eq!(legacy::access_flags(a.access, legacy::AccessKind::InnerClass), access_flags(b.access, AccessKind::InnerClass));

                    let (cut, any_cut) = cut_at_reserved(&a);
                    for owner in ["java/lang/Object", "com/example/Hello", "java/lang/String"] {
                        for cap in [0, 1, 1024] {
                            let (found, incomplete) = legacy::references(&cut, owner, None, cap);
                            assert_eq!(
                                serde_json::to_value((found, incomplete || any_cut)).unwrap(),
                                serde_json::to_value(references(&b, owner, None, cap)).unwrap()
                            );
                        }
                    }
                    for (a, b) in a.methods.iter().zip(&b.methods) {
                        if let (Some(a), Some(b)) = (&a.code, &b.code) {
                            assert_eq!(
                                serde_json::to_value(decoded(&a.bytecode)).unwrap(),
                                serde_json::to_value(crate::java_ops::decode(&b.bytecode, 1024)).unwrap()
                            );
                        }
                    }
                }
                (Err(a), Err(b)) => assert_eq!(a, b),
                _ => panic!("Java class admission mismatch"),
            }
        }
    }
}
