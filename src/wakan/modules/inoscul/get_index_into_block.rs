use crate::wakan::wireless_nodes::inoscul_node::inoscul::{BLOCK_SIZE_BITS, LEVELS, get_start_address_of_block_address_is_in};

pub fn get_index_into_block(address:u64, level: usize)-> usize {
    let x =(address - get_start_address_of_block_address_is_in(address, level-1).unwrap()) as usize;
    let shift =((LEVELS-1) - level) * BLOCK_SIZE_BITS;
    println!("shift:{shift}\nthiny:{x:64b}");
    (x >> shift) & 0b11111111
    
}
#[cfg(test)]
mod tests {
    use qol::assert_specimen;
    use super::*;
    #[test]
    fn get_index_into_block_level_6_test(){
       assert_specimen!(
            get_index_into_block(0b1_00000001 ,6),
            1
        );
        assert_specimen!(
            get_index_into_block(0b1_00000001 + 256 ,6),
            1
        );
   }
    #[test]
    fn get_index_into_block_level_5_test(){
        let start_of_second_block = 255 * 256;
        let second_bucket = 0b1_00000001 * 2;
       assert_specimen!(
            get_index_into_block(start_of_second_block + second_bucket ,6),
            2
        )
    }
}
