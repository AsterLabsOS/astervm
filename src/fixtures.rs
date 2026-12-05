//! Development fixture: a hand-assembled bytecode app used by VM tests.
//!
//! The shipped welcome app is compiled from `apps/os/welcome/app.juno` by the
//! `juno` compiler during the kernel build.

use crate::asm::{Assembler, ModuleBuilder};
use crate::format::Type;
use crate::package;
use alloc::vec::Vec;

const IMPORT_LOG: u32 = 0;
const IMPORT_WIDTH: u32 = 1;
const IMPORT_HEIGHT: u32 = 2;
const IMPORT_CLEAR: u32 = 3;
const IMPORT_TEXT: u32 = 5;
const IMPORT_PRESENT: u32 = 6;
const IMPORT_NOTIFY: u32 = 7;
const IMPORT_ROUND: u32 = 8;

pub fn welcome_manifest() -> &'static str {
    include_str!("../tests/fixtures/welcome-manifest.toml")
}

pub fn welcome_module() -> Vec<u8> {
    let mut asm = Assembler::new();

    let (a_offset, a_len) = asm.string("A");
    let (aster_offset, aster_len) = asm.string("ASTER");
    let (runtime_offset, runtime_len) = asm.string("AVM RUNTIME");
    let (bytecode_offset, bytecode_len) = asm.string("BYTECODE APP");
    let (drew_offset, drew_len) = asm.string("ASTER:VM app drew frame");
    let (allow_offset, allow_len) = asm.string("NOTIFICATIONS");
    let (title_offset, title_len) = asm.string("Aster");
    let (body_offset, body_len) = asm.string("Your first bytecode app is running.");

    // r30..r37 hold string references.
    intern(&mut asm, 30, a_offset, a_len);
    intern(&mut asm, 31, aster_offset, aster_len);
    intern(&mut asm, 32, runtime_offset, runtime_len);
    intern(&mut asm, 33, bytecode_offset, bytecode_len);
    intern(&mut asm, 34, drew_offset, drew_len);
    intern(&mut asm, 35, allow_offset, allow_len);
    intern(&mut asm, 36, title_offset, title_len);
    intern(&mut asm, 37, body_offset, body_len);

    // Clear to a dark desktop colour.
    asm.const_i32(0, 0x0d1117);
    asm.call_import(IMPORT_CLEAR, 1);

    // r10 = width, r11 = height.
    asm.call_import(IMPORT_WIDTH, 0);
    asm.reg(isa_mov(), 10, 0);
    asm.call_import(IMPORT_HEIGHT, 0);
    asm.reg(isa_mov(), 11, 0);

    // r12 = cx, r13 = cy.
    asm.const_i32(14, 2);
    asm.reg3(isa_div_u(), 12, 10, 14);
    asm.reg3(isa_div_u(), 13, 11, 14);

    // Layout is proportional to the compositor-owned content surface, so the
    // same bytecode looks right at 1280x800 and 1920x1080.
    // r38 = app icon size, r39/r40 = icon origin, r41 = glyph scale.
    mul_div_round(&mut asm, 38, 11, 20, 100);
    asm.const_i32(0, 2);
    asm.reg3(isa_div_u(), 1, 38, 0);
    asm.reg3(isa_sub(), 39, 12, 1);
    mul_div(&mut asm, 40, 11, 32, 100);
    asm.reg3(isa_sub(), 40, 13, 40);
    mul_div_round(&mut asm, 41, 11, 10, 540);

    // Rounded app icon with a large A, rather than a blocky scaled glyph.
    asm.reg(isa_mov(), 0, 39);
    asm.reg(isa_mov(), 1, 40);
    asm.reg(isa_mov(), 2, 38);
    asm.reg(isa_mov(), 3, 38);
    asm.reg(isa_mov(), 4, 38);
    asm.const_i32(6, 5);
    asm.reg3(isa_div_u(), 4, 4, 6);
    asm.const_i32(5, 0x2f81f7);
    asm.call_import(IMPORT_ROUND, 6);

    asm.reg(isa_mov(), 0, 38);
    asm.const_i32(6, 2);
    asm.reg3(isa_div_u(), 0, 0, 6);
    asm.reg(isa_mov(), 1, 41);
    asm.const_i32(6, 5);
    asm.reg3(isa_mul(), 1, 1, 6);
    asm.const_i32(6, 2);
    asm.reg3(isa_div_u(), 1, 1, 6);
    asm.reg3(isa_sub(), 0, 0, 1);
    asm.reg3(isa_add(), 0, 0, 39);
    asm.reg(isa_mov(), 1, 38);
    asm.reg(isa_mov(), 2, 41);
    asm.const_i32(6, 7);
    asm.reg3(isa_mul(), 2, 2, 6);
    asm.const_i32(6, 2);
    asm.reg3(isa_div_u(), 2, 2, 6);
    asm.reg3(isa_sub(), 1, 1, 2);
    asm.const_i32(6, 2);
    asm.reg3(isa_div_u(), 1, 1, 6);
    asm.reg3(isa_add(), 1, 1, 40);
    asm.reg(isa_mov(), 2, 41);
    asm.const_i32(3, 0xf2f2f2);
    asm.reg(isa_mov(), 4, 30);
    asm.call_import(IMPORT_TEXT, 5);

    // r42/r44 = text scales, r43/r45/r46 = offsets, r47 = BYTECODE scale.
    mul_div_round(&mut asm, 42, 11, 4, 540); // ASTER
    mul_div_round(&mut asm, 44, 11, 2, 540); // AVM RUNTIME
    asm.const_i32(47, 1); // BYTECODE APP
    mul_div(&mut asm, 43, 11, 1, 100);
    asm.const_i32(0, 0);
    asm.reg3(isa_sub(), 43, 0, 43);
    mul_div(&mut asm, 45, 11, 8, 100);
    mul_div(&mut asm, 46, 11, 13, 100);

    centered_text_var(&mut asm, 12, 13, 43, 42, 0xf2f2f2, 31, 5);
    centered_text_var(&mut asm, 12, 13, 45, 44, 0x8b949e, 32, 11);
    centered_text_var(&mut asm, 12, 13, 46, 47, 0x6e7681, 33, 12);

    // Row of tiles. This exercises arithmetic, comparisons, branches, calls and
    // host imports in one small loop.
    asm.const_i32(14, 0); // i
    asm.const_i32(15, 8); // count
    mul_div_round(&mut asm, 16, 10, 24, 768); // tile width
    mul_div(&mut asm, 17, 10, 12, 768); // gap
    asm.const_i32(18, 1); // one
    asm.const_i32(21, 0x2f81f7); // base colour
    // r19 = cx - w*138/768 (x0)
    mul_div_round(&mut asm, 19, 10, 138, 768);
    asm.reg3(isa_sub(), 19, 12, 19);
    // r20 = cy + h*28/100 (y0)
    mul_div(&mut asm, 20, 11, 28, 100);
    asm.reg3(isa_add(), 20, 13, 20);

    asm.label("tile_loop");
    asm.reg3(isa_lt_s(), 0, 14, 15);
    asm.br_if_not(0, "tile_done");
    // x = x0 + i * (tile + gap)
    asm.reg3(isa_mul(), 1, 14, 16);
    asm.reg3(isa_mul(), 2, 14, 17);
    asm.reg3(isa_add(), 1, 1, 2);
    asm.reg3(isa_add(), 1, 1, 19);
    asm.reg(isa_mov(), 0, 1); // arg x
    asm.reg(isa_mov(), 1, 20); // arg y
    asm.reg(isa_mov(), 2, 16); // arg w
    asm.reg(isa_mov(), 3, 16); // arg h
    asm.reg(isa_mov(), 4, 16); // radius
    asm.const_i32(6, 4);
    asm.reg3(isa_div_u(), 4, 4, 6);
    asm.const_i32(6, 16);
    asm.reg3(isa_shl(), 5, 14, 6);
    asm.reg3(isa_or(), 5, 21, 5); // colour
    asm.call_import(IMPORT_ROUND, 6);
    asm.reg3(isa_add(), 14, 14, 18);
    asm.jump("tile_loop");

    asm.label("tile_done");

    // Progress bar near the bottom, also width/height relative.
    mul_div_round(&mut asm, 22, 10, 440, 768); // bar width
    mul_div(&mut asm, 23, 11, 10, 540); // bar height
    asm.const_i32(0, 2);
    asm.reg3(isa_div_u(), 1, 22, 0);
    asm.reg3(isa_sub(), 0, 12, 1); // x
    mul_div(&mut asm, 1, 11, 16, 100);
    asm.reg3(isa_sub(), 1, 11, 1); // y
    asm.reg(isa_mov(), 24, 1); // keep bar y
    asm.reg(isa_mov(), 2, 22);
    asm.reg(isa_mov(), 3, 23);
    asm.reg(isa_mov(), 4, 23);
    asm.const_i32(6, 2);
    asm.reg3(isa_div_u(), 4, 4, 6);
    asm.const_i32(5, 0x21262d);
    asm.call_import(IMPORT_ROUND, 6);

    // Fill: 65% of the bar, centred, four pixels inside.
    asm.const_i32(0, 286);
    asm.reg3(isa_mul(), 22, 22, 0);
    asm.const_i32(0, 440);
    asm.reg3(isa_div_u(), 22, 22, 0);
    asm.const_i32(0, 2);
    asm.reg3(isa_div_u(), 1, 22, 0);
    asm.reg3(isa_sub(), 0, 12, 1);
    asm.reg(isa_mov(), 1, 24);
    mul_div(&mut asm, 2, 11, 3, 540);
    asm.reg3(isa_add(), 1, 1, 2);
    asm.reg(isa_mov(), 2, 22);
    mul_div_round(&mut asm, 3, 11, 4, 540);
    asm.reg(isa_mov(), 4, 3);
    asm.const_i32(6, 2);
    asm.reg3(isa_div_u(), 4, 4, 6);
    asm.const_i32(5, 0x2f81f7);
    asm.call_import(IMPORT_ROUND, 6);

    asm.call_import(IMPORT_PRESENT, 0);

    // Tell the developer console that the frame came from bytecode.
    asm.reg(isa_mov(), 0, 34);
    asm.call_import(IMPORT_LOG, 1);

    // This is the sensitive request. The manifest declares it, so the runtime
    // asks the user; it is not pre-granted at launch.
    asm.reg(isa_mov(), 0, 36);
    asm.reg(isa_mov(), 1, 37);
    asm.call_import(IMPORT_NOTIFY, 2);

    asm.reg(isa_mov(), 0, 34);
    asm.call_import(IMPORT_LOG, 1);

    asm.const_i32(0, 0);
    asm.ret();
    let (code, data) = asm.finish();

    let mut module = ModuleBuilder::new();
    module.managed_heap();
    let t_main = module.type_function(&[], Some(Type::I32));
    let t_fill = module.type_function(
        &[Type::I32, Type::I32, Type::I32, Type::I32, Type::I32],
        Some(Type::Unit),
    );
    let t_fill_round = module.type_function(
        &[
            Type::I32,
            Type::I32,
            Type::I32,
            Type::I32,
            Type::I32,
            Type::I32,
        ],
        Some(Type::Unit),
    );
    let t_clear = module.type_function(&[Type::I32], Some(Type::Unit));
    let t_present = module.type_function(&[], Some(Type::Unit));
    let t_notify = module.type_function(&[Type::String, Type::String], Some(Type::Unit));
    let t_log = module.type_function(&[Type::String], Some(Type::Unit));
    let t_size = module.type_function(&[], Some(Type::I32));
    let t_text = module.type_function(
        &[Type::I32, Type::I32, Type::I32, Type::I32, Type::String],
        Some(Type::Unit),
    );

    module.import("aster.log", "write", t_log, 1);
    module.import("aster.ui", "width", t_size, 1);
    module.import("aster.ui", "height", t_size, 1);
    module.import("aster.ui", "clear", t_clear, 1);
    module.import("aster.ui", "fill_rect", t_fill, 1);
    module.import("aster.ui", "text", t_text, 1);
    module.import("aster.ui", "present", t_present, 1);
    module.import("aster.notify", "post", t_notify, 1);
    module.import("aster.ui", "fill_round_rect", t_fill_round, 1);

    let app = module.function(t_main, 48);
    module.code(app, code);
    module.export("main", app);
    module.memory(1, 4);
    module.data(data);
    module.build()
}

pub fn welcome_package() -> Vec<u8> {
    let module = welcome_module();
    let manifest = welcome_manifest().as_bytes();
    package::build(
        &[
            ("manifest.toml", manifest),
            ("modules/app.avmb", module.as_slice()),
        ],
        true,
    )
}

fn intern(asm: &mut Assembler, register: u8, offset: u32, length: u32) {
    asm.const_i32(0, offset as i32);
    asm.const_i32(1, length as i32);
    asm.string_new(register, 0, 1);
}

#[allow(clippy::too_many_arguments)]
fn centered_text_var(
    asm: &mut Assembler,
    cx: u8,
    cy: u8,
    dy: u8,
    scale: u8,
    color: i32,
    text: u8,
    chars: i32,
) {
    // width = (chars * 6 - 1) * scale / 2
    asm.const_i32(0, chars * 6 - 1);
    asm.reg3(isa_mul(), 0, 0, scale);
    asm.const_i32(1, 2);
    asm.reg3(isa_div_u(), 0, 0, 1);
    asm.reg3(isa_sub(), 0, cx, 0);
    asm.reg3(isa_add(), 1, cy, dy);
    asm.reg(isa_mov(), 2, scale);
    asm.const_i32(3, color);
    asm.reg(isa_mov(), 4, text);
    asm.call_import(IMPORT_TEXT, 5);
}

/// dest = source * multiplier / divisor. Clobbers r6.
fn mul_div(asm: &mut Assembler, dest: u8, source: u8, multiplier: i32, divisor: i32) {
    asm.const_i32(6, multiplier);
    asm.reg3(isa_mul(), dest, source, 6);
    asm.const_i32(6, divisor);
    asm.reg3(isa_div_u(), dest, dest, 6);
}

/// dest = round(source * multiplier / divisor). Clobbers r6 and r7.
fn mul_div_round(asm: &mut Assembler, dest: u8, source: u8, multiplier: i32, divisor: i32) {
    asm.const_i32(6, multiplier);
    asm.reg3(isa_mul(), dest, source, 6);
    asm.const_i32(7, divisor / 2);
    asm.reg3(isa_add(), dest, dest, 7);
    asm.const_i32(6, divisor);
    asm.reg3(isa_div_u(), dest, dest, 6);
}

// Local opcode aliases keep the fixture readable without importing every
// instruction variant.
fn isa_mov() -> crate::isa::Op {
    crate::isa::Op::Mov
}
fn isa_add() -> crate::isa::Op {
    crate::isa::Op::I32Add
}
fn isa_sub() -> crate::isa::Op {
    crate::isa::Op::I32Sub
}
fn isa_mul() -> crate::isa::Op {
    crate::isa::Op::I32Mul
}
fn isa_div_u() -> crate::isa::Op {
    crate::isa::Op::I32DivU
}
fn isa_shl() -> crate::isa::Op {
    crate::isa::Op::I32Shl
}
fn isa_or() -> crate::isa::Op {
    crate::isa::Op::I32Or
}
fn isa_lt_s() -> crate::isa::Op {
    crate::isa::Op::I32LtS
}
