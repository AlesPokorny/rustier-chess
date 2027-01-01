pub fn get_neighboring_and_own_files(file: u8) -> impl Iterator<Item = u8> {
    (-1..=1).filter_map(move |file_offset| {
        let new_file = file as i8 + file_offset;
        (0..8).contains(&new_file).then_some(new_file as u8)
    })
}
