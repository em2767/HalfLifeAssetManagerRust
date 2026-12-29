//! Half-float conversions matching the legacy `HalfToFloat` / `FloatToHalf`.

pub fn half_to_float(half: u16) -> f32 {
    let sign = u32::from(half & 0x8000) << 16;
    let mut exponent = u32::from((half >> 10) & 0x1F);
    let mut mantissa = u32::from(half & 0x03FF);

    let bits = if exponent == 0 {
        if mantissa == 0 {
            sign
        } else {
            exponent = 127 - 15 + 1;
            while (mantissa & 0x0400) == 0 {
                mantissa <<= 1;
                exponent = exponent.wrapping_sub(1);
            }
            mantissa &= 0x03FF;
            sign | (exponent << 23) | (mantissa << 13)
        }
    } else if exponent == 0x1F {
        let mut bits = sign | 0x7F80_0000 | (mantissa << 13);
        if mantissa != 0 {
            bits |= 0x0040_0000;
        }
        bits
    } else {
        exponent += 127 - 15;
        sign | (exponent << 23) | (mantissa << 13)
    };

    f32::from_bits(bits)
}

pub fn float_to_half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = (bits >> 23) & 0xFF;
    let mut mantissa = bits & 0x007F_FFFF;

    if exponent == 0xFF {
        if mantissa == 0 {
            return sign | 0x7C00;
        }
        return sign | 0x7C00 | 0x0200 | ((mantissa >> 13) as u16);
    }

    let new_exponent = exponent as i32 - 127 + 15;
    if new_exponent >= 0x1F {
        return sign | 0x7C00;
    }
    if new_exponent <= 0 {
        if new_exponent < -10 {
            return sign;
        }
        mantissa |= 0x0080_0000;
        let shift = (14 - new_exponent) as u32;
        let rounded = (mantissa >> shift) + ((mantissa >> (shift - 1)) & 1);
        return sign | (rounded as u16);
    }

    mantissa += 0x0000_1000;
    if (mantissa & 0x0080_0000) != 0 {
        if new_exponent + 1 >= 0x1F {
            return sign | 0x7C00;
        }
        return sign | (((new_exponent + 1) as u16) << 10);
    }
    sign | ((new_exponent as u16) << 10) | ((mantissa >> 13) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_common_values() {
        for value in [0.0f32, 1.0, -1.0, 0.5, 2.5, -0.125, 65504.0] {
            let half = float_to_half(value);
            let back = half_to_float(half);
            assert!(
                (back - value).abs() <= value.abs() * 0.001 + 1e-6,
                "{value} -> {half:#06x} -> {back}"
            );
        }
        assert!(half_to_float(0x7C00).is_infinite());
        assert!(half_to_float(0xFC00).is_infinite() && half_to_float(0xFC00).is_sign_negative());
        assert!(half_to_float(0x7E00).is_nan());
        assert_eq!(float_to_half(f32::INFINITY), 0x7C00);
        assert_eq!(float_to_half(0.0), 0);
    }
}
