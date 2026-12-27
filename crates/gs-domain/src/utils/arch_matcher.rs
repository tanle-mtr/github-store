use std::sync::OnceLock;

use regex::Regex;

use crate::models::Arch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchMatch {
    Known(Arch),
    Universal,
    Foreign,
}

fn boundary(tokens: &[&str]) -> Regex {
    Regex::new(&format!("(^|[^a-z0-9])({})([^a-z0-9]|$)", tokens.join("|"))).unwrap()
}

struct Patterns {
    universal: Regex,
    x86_64: Regex,
    arm64: Regex,
    x86: Regex,
    arm: Regex,
    foreign: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        universal: boundary(&["universal", "noarch", "all-arch", "fat", "any"]),
        x86_64: boundary(&["x86[_-]64", "amd64", "win64", "x64"]),
        arm64: boundary(&[
            "aarch64",
            "arm64",
            "arm64-v8a",
            "armv8a",
            "armv8l",
            "armv8",
            "arm-v8",
            "v8a",
        ]),
        x86: boundary(&["i386", "i586", "i686", "ia32", "win32", "x86", "386"]),
        arm: boundary(&[
            "armeabi-v7a",
            "armeabi",
            "armv7l",
            "armv7a",
            "armv7",
            "armv6l",
            "armv6",
            "armhf",
            "armel",
            "arm-v7",
            "arm32",
            "v7a",
            "arm",
        ]),
        foreign: boundary(&[
            "riscv64",
            "riscv",
            "ppc64le",
            "ppc64",
            "powerpc",
            "ppc",
            "s390x",
            "loong64",
            "loongarch",
            "mips64",
            "mips",
            "sparc64",
            "sparc",
        ]),
    })
}

pub fn match_architecture(asset_name: &str) -> ArchMatch {
    let p = patterns();
    let name = asset_name.to_lowercase().replace('_', "-");
    if p.universal.is_match(&name) {
        ArchMatch::Universal
    } else if p.x86_64.is_match(&name) {
        ArchMatch::Known(Arch::X86_64)
    } else if p.arm64.is_match(&name) {
        ArchMatch::Known(Arch::Aarch64)
    } else if p.x86.is_match(&name) {
        ArchMatch::Known(Arch::X86)
    } else if p.arm.is_match(&name) {
        ArchMatch::Known(Arch::Arm)
    } else if p.foreign.is_match(&name) {
        ArchMatch::Foreign
    } else {
        ArchMatch::Universal
    }
}

pub fn detect_architecture(asset_name: &str) -> Option<Arch> {
    match match_architecture(asset_name) {
        ArchMatch::Known(a) => Some(a),
        _ => None,
    }
}

pub fn is_compatible(asset_name: &str, system_arch: Arch) -> bool {
    match match_architecture(asset_name) {
        ArchMatch::Universal => true,
        ArchMatch::Foreign => false,
        ArchMatch::Known(asset_arch) => match system_arch {
            Arch::X86_64 => asset_arch == Arch::X86_64 || asset_arch == Arch::X86,
            Arch::Aarch64 => asset_arch == Arch::Aarch64 || asset_arch == Arch::Arm,
            Arch::X86 => asset_arch == Arch::X86,
            Arch::Arm => asset_arch == Arch::Arm,
            Arch::Unknown => true,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_detection() {
        assert_eq!(
            match_architecture("app-x86_64.exe"),
            ArchMatch::Known(Arch::X86_64)
        );
        assert_eq!(
            match_architecture("app-amd64.deb"),
            ArchMatch::Known(Arch::X86_64)
        );
        assert_eq!(
            match_architecture("app-aarch64.dmg"),
            ArchMatch::Known(Arch::Aarch64)
        );
        assert_eq!(
            match_architecture("app-arm64-v8a.apk"),
            ArchMatch::Known(Arch::Aarch64)
        );
        assert_eq!(
            match_architecture("app-win32.exe"),
            ArchMatch::Known(Arch::X86)
        );
        assert_eq!(
            match_architecture("app-armv7.apk"),
            ArchMatch::Known(Arch::Arm)
        );
        assert_eq!(match_architecture("app-riscv64.deb"), ArchMatch::Foreign);
        assert_eq!(match_architecture("setup.exe"), ArchMatch::Universal);
        assert!(is_compatible("app-x86.exe", Arch::X86_64));
        assert!(!is_compatible("app-arm64.exe", Arch::X86_64));
    }
}
