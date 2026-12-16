use crate::wakan::wireless_nodes::inoscul_node::inoscul::{BLOCK_SIZE_BITS, LEVELS};

pub fn block_width_at_level_minus_one(level:u8) -> Result<u64, &'static str> {
     if level as usize >= LEVELS {
        return Err("request level was higher than max level")
     }
    Ok(
        (
           u64::MAX >> (level+1) * BLOCK_SIZE_BITS as u8
        )as u64
    )
}

#[cfg(test)]
mod tests {
    use qol::assert_specimen;
    use super::*;


    #[test]
    fn block_width_at_level_minus_one_coverage_test(){
        assert_specimen!(
            (block_width_at_level_minus_one(0).unwrap() as u128 + 1) * 256,
                //12345678
            u64::MAX as u128+1
        );
    }
    #[test]
    fn block_width_at_level_minus_one_test(){

    let s = [
        0b1_00000000_00000000_00000000_00000000_00000000_00000000_00000000, //1
        0b1_00000000_00000000_00000000_00000000_00000000_00000000, //2
        0b1_00000000_00000000_00000000_00000000_00000000,//3
        0b1_00000000_00000000_00000000_00000000,//4
        0b1_00000000_00000000_00000000,//5
        0b1_00000000_00000000,//6
        0b1_00000000,//7
        0b1,//8
    ];

        for l in 0..7{
            assert_specimen!(
                block_width_at_level_minus_one(l).unwrap()+1,
                    //12345678
                s[l as usize]
            );
        }

    }
}
