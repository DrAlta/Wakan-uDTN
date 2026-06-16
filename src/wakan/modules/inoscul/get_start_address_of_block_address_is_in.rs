use crate::wakan::wireless_nodes::inoscul_node::inoscul::{BITS_OF_ADDRESS_PER_LEVEL, LEVELS};

pub fn get_start_address_of_block_address_is_in(address:u64, level: u8) -> Result<u64, &'static str> {
    if level > LEVELS {
        return Err("rquested level was higher than highest level")
    }
    let shift = ((LEVELS) - level) * BITS_OF_ADDRESS_PER_LEVEL;
    Ok(address & u64::MAX << shift)
}


#[cfg(test)]
mod tests {
    use qol::assert_specimen;
    use super::*;
    #[test]
    fn get_start_address_of_block_address_is_in_test(){
        let a = [
        //    12345678
            0b00000001_11111111_11111111_11111111_11111111_11111111_11111111_11111111,//1
            0b00000001_11111111_11111111_11111111_11111111_11111111_11111111,//2
            0b00000001_11111111_11111111_11111111_11111111_11111111,//3
            0b00000001_11111111_11111111_11111111_11111111,//4
            0b00000001_11111111_11111111_11111111,//5
            0b00000001_11111111_11111111,//6
            0b00000001_11111111,//7
            0b00000001_u64, //8
        ];
        let s = [
            0b00000001_00000000_00000000_00000000_00000000_00000000_00000000_00000000_u64, //1
            0b00000001_00000000_00000000_00000000_00000000_00000000_00000000_u64, //2
            0b00000001_00000000_00000000_00000000_00000000_00000000_u64, //3
            0b00000001_00000000_00000000_00000000_00000000_u64, //4
            0b00000001_00000000_00000000_00000000_u64, //5
            0b00000001_00000000_00000000_u64, //6
            0b00000001_00000000_u64, //7
            0b00000001//8
        ];
        for (l, address) in a.into_iter().enumerate() {
        println!("level:{l}");
            assert_specimen!(
                get_start_address_of_block_address_is_in(address, l),
                Ok(s[l])
            );
        }        
    }
}
