//! Tests for the optional shaping path (cargo test --features text-shaping).
use crate::bidi::{self, BidiChar};

#[test]
fn bidi_paragraph_context_line_and_mirror() {
    assert_eq!(bidi::strong_direction('A' as u32), 0);
    assert_eq!(bidi::strong_direction(0x628), 1);
    assert_eq!(bidi::strong_direction(0x5d0), 1);
    assert_eq!(bidi::strong_direction('1' as u32), -1);
    assert_eq!(bidi::strong_direction('(' as u32), -1);
    assert_eq!(bidi::paragraph(&mut [], -1), 0);
    bidi::line(&[], 0, 0, 0, &mut [], &mut []);
    let mut c: Vec<BidiChar> = [
        0x627u32, ' ' as u32, '1' as u32, '2' as u32, ' ' as u32, 'a' as u32, ' ' as u32, 0x628,
    ]
    .iter()
    .map(|&cp| BidiChar {
        cp,
        ..Default::default()
    })
    .collect();
    let mut order = [0usize; 8];
    let mut levels = [0u8; 8];
    let base = bidi::paragraph(&mut c, -1);
    assert!(base == 1 && c[2].level == 2 && c[3].level == 2);
    bidi::line(&c, 2, 3, base, &mut order, &mut levels);
    assert!(order[0] == 4 && order[1] == 2 && order[2] == 3);
    assert!(levels[2] == 1 && c[2].level == 2);
    bidi::line(&c, 5, 2, base, &mut order, &mut levels);
    assert!(order[0] == 6 && order[1] == 5 && c[5].level == 2);
    bidi::line(&c, 0, 8, base, &mut order, &mut levels);
    assert!(bidi::mirror('(' as u32, 1) == ')' as u32 && bidi::mirror('(' as u32, 2) == '(' as u32);
    assert_eq!(bidi::mirror(0x2264, 1), 0x2265);
    assert_eq!(bidi::mirror(0x627, 1), 0x627);
}
