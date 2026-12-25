//! The sticker pack bundled with the app.

/// Category of the bundled pack.
pub(crate) const AMI_FAT_CAT_CATE_ID: u64 = 99901;

pub(crate) const AMI_FAT_CAT_ITEMS: &[(u64, &str, &[u8], &[u8])] = &[
    (999001, "01. Múa bụng cười hả hê", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_01.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_01.gif")),
    (999002, "02. Cúi chào tạm biệt (Bye)", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_02.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_02.gif")),
    (999003, "03. Xoa tay cười gian xảo", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_03.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_03.gif")),
    (999004, "04. Cười tít mắt cute", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_04.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_04.gif")),
    (999005, "05. Dậm chân giận dỗi", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_05.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_05.gif")),
    (999006, "06. Bắn tim yêu thương", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_06.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_06.gif")),
    (999007, "07. Khóc nức nở dưới vòi sen", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_07.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_07.gif")),
    (999008, "08. Nằm bẹp thở dài", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_08.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_08.gif")),
    (999009, "09. Mắt lấp lánh cầu xin", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_09.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_09.gif")),
    (999010, "10. Chống cằm mắt long lanh", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_10.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_10.gif")),
    (999011, "11. Ngửa cổ cười nắc nẻ", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_11.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_11.gif")),
    (999012, "12. Liếc xéo khó chịu", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_12.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_12.gif")),
    (999013, "13. Bò lết lén lút", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_13.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_13.gif")),
    (999014, "14. Ngồi trước bát ăn mặt kiêu", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_14.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_14.gif")),
    (999015, "15. Nhảy lắc mông rung lắc", include_bytes!("../assets/ami_fat_cat/ami_fat_cat_15.png"), include_bytes!("../assets/ami_fat_cat/ami_fat_cat_15.gif")),
];

pub(crate) fn get_ami_fat_cat_gif(sticker_id: u64) -> Option<(&'static str, &'static [u8], &'static [u8])> {
    AMI_FAT_CAT_ITEMS
        .iter()
        .find(|&&(sid, _, _, _)| sid == sticker_id)
        .map(|&(_, label, png, gif)| (label, png, gif))
}
