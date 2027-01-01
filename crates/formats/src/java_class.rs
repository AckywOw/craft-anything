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
        class.warnings.retain(|w| !is_cut_off(w));
        let said = format!("{class:?}");
        let new = format!(", deprecated: {}, synthetic_attr: {}, pool: ", class.deprecated, class.synthetic_attr);
        let old = said.replacen(&new, ", pool: ", 1);
        assert_ne!(said, old, "the class says whether it is deprecated or synthetic");
        old
    }
    /// The warning that the attributes of a field, a method or its code are cut off, which is new.
    fn is_cut_off(warning: &str) -> bool {
        ["field", "method", "Code"].iter().any(|what| warning == format!("{what} attribute table ended early"))
    }
    /// `data` with the text `from` of its constant pool as `to`.
    fn renamed(data: &[u8], from: &str, to: &str) -> Vec<u8> {
        let entry = |text: &str| [&[1, 0, text.len() as u8], text.as_bytes()].concat();
        let at = data.windows(from.len() + 3).position(|bytes| bytes == entry(from)).expect("the text");
        [&data[..at], &entry(to), &data[at + from.len() + 3..]].concat()
    }
    /// The shared reader says what the old one could not, where it is so and nowhere else.
    #[test]
    fn cut_off_attributes_and_deprecated_and_synthetic_classes_are_reported() {
        let hello = craft_anything_testkit::java::hello_class();
        let class = parse(&hello).unwrap();
        // The last method ends where the class's own attributes start: their number, and the name, the length and the
        // value of one. Its code is all it has, under a name and a length, and ends with the number of the code's
        // attributes.
        let end = hello.len() - 10;
        let code = class.methods.last().and_then(|method| method.code.as_ref()).expect("its code");
        let in_method = end - (6 + 12 + code.bytecode.len() + 8 * code.exceptions.len());
        // The last field is `public static final long BIG`, with one attribute: cut in the middle of its length, whose
        // rest then reads as the number of methods.
        let text = |text: &str| class.pool.iter().position(|c| matches!(c, Const::Utf8(s) if s == text)).expect("a text") as u16;
        let big: Vec<u8> = [0x19, text("BIG"), text("J"), 1].iter().flat_map(|n: &u16| n.to_be_bytes()).collect();
        let in_field = hello.windows(big.len()).position(|bytes| bytes == big).expect("the field") + big.len() + 4;
        let mut in_code = hello.clone();
        in_code[end - 1] = 1;
        let samples = [
            (hello.clone(), None, false, false),
            (hello[..in_field].to_vec(), Some("field"), false, false),
            (hello[..in_method].to_vec(), Some("method"), false, false),
            (in_code, Some("Code"), false, false),
            (renamed(&hello, "SourceFile", "Deprecated"), None, true, false),
            (renamed(&hello, "SourceFile", "Synthetic"), None, false, true),
        ];
        for (data, cut, deprecated, synthetic) in samples {
            let (old, new) = (legacy::parse(&data).unwrap(), parse(&data).unwrap());
            let warnings: Vec<&String> = new.warnings.iter().filter(|w| is_cut_off(w)).collect();
            let expected: Vec<String> = cut.iter().map(|what| format!("{what} attribute table ended early")).collect();
            assert_eq!(warnings, expected.iter().collect::<Vec<_>>());
            assert_eq!((new.deprecated, new.synthetic_attr), (deprecated, synthetic), "{cut:?}");
            assert_eq!(format!("{old:?}"), as_the_old_reader_said(&new), "and nothing else differs");
        }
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
