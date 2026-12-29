//! Compatibility shim for MinGW-w64 ws2_32 import libraries lacking `GetHostNameW`.
//!
//! Rust's Windows GNU standard library references `GetHostNameW`, but older
//! MinGW-w64 releases do not export it from their import library. The symbol is
//! defined in assembly rather than as a `#[no_mangle]` Rust item so rustc does
//! not add it to the DLL export list (which would shift the add-on ABI ordinal
//! numbers). It forwards to the universally available `GetComputerNameW`.

#[cfg(all(windows, target_env = "gnu", target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _GetHostNameW@8
    .def _GetHostNameW@8; .scl 2; .type 32; .endef
_GetHostNameW@8:
    push ebp
    mov ebp, esp
    push esi
    mov esi, [ebp + 8]
    mov ecx, [ebp + 12]
    test esi, esi
    jz 2f
    test ecx, ecx
    jz 2f
    sub esp, 4
    mov [esp], ecx
    mov edx, esp
    push edx
    push esi
    call _GetComputerNameW@8
    add esp, 4
    test eax, eax
    sete al
    movzx eax, al
    neg eax
    pop esi
    pop ebp
    ret 8
2:
    mov eax, -1
    pop esi
    pop ebp
    ret 8
    "#
);
