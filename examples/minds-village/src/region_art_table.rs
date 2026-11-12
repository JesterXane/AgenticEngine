// Written by `cargo run -p minds-village --bin minds-village-pack`. Do not edit by hand.

pub(crate) const TABLE: &[(&str, &[&[u8]])] = &[
    (
        "wood",
        &[
            include_bytes!("../assets/regions/region-wood-1.png") as &[u8],
            include_bytes!("../assets/regions/region-wood-2.png") as &[u8],
            include_bytes!("../assets/regions/region-wood-3.png") as &[u8],
        ],
    ),
    (
        "ford",
        &[
            include_bytes!("../assets/regions/region-ford-1.png") as &[u8],
            include_bytes!("../assets/regions/region-ford-2.png") as &[u8],
            include_bytes!("../assets/regions/region-ford-3.png") as &[u8],
            include_bytes!("../assets/regions/region-ford-4.png") as &[u8],
        ],
    ),
    (
        "green",
        &[
            include_bytes!("../assets/regions/region-green-1.png") as &[u8],
            include_bytes!("../assets/regions/region-green-2.png") as &[u8],
            include_bytes!("../assets/regions/region-green-3.png") as &[u8],
            include_bytes!("../assets/regions/region-green-4.png") as &[u8],
        ],
    ),
    (
        "chapel",
        &[
            include_bytes!("../assets/regions/region-chapel-1.png") as &[u8],
            include_bytes!("../assets/regions/region-chapel-2.png") as &[u8],
            include_bytes!("../assets/regions/region-chapel-3.png") as &[u8],
        ],
    ),
    (
        "farm",
        &[
            include_bytes!("../assets/regions/region-farm-1.png") as &[u8],
            include_bytes!("../assets/regions/region-farm-2.png") as &[u8],
            include_bytes!("../assets/regions/region-farm-3.png") as &[u8],
            include_bytes!("../assets/regions/region-farm-4.png") as &[u8],
        ],
    ),
    (
        "mill",
        &[
            include_bytes!("../assets/regions/region-mill-1.png") as &[u8],
            include_bytes!("../assets/regions/region-mill-2.png") as &[u8],
            include_bytes!("../assets/regions/region-mill-3.png") as &[u8],
            include_bytes!("../assets/regions/region-mill-4.png") as &[u8],
        ],
    ),
    (
        "market",
        &[
            include_bytes!("../assets/regions/region-market-1.png") as &[u8],
            include_bytes!("../assets/regions/region-market-2.png") as &[u8],
            include_bytes!("../assets/regions/region-market-3.png") as &[u8],
            include_bytes!("../assets/regions/region-market-4.png") as &[u8],
        ],
    ),
    (
        "smithy",
        &[
            include_bytes!("../assets/regions/region-smithy-1.png") as &[u8],
            include_bytes!("../assets/regions/region-smithy-2.png") as &[u8],
            include_bytes!("../assets/regions/region-smithy-3.png") as &[u8],
        ],
    ),
    (
        "orchard",
        &[
            include_bytes!("../assets/regions/region-orchard-1.png") as &[u8],
            include_bytes!("../assets/regions/region-orchard-2.png") as &[u8],
            include_bytes!("../assets/regions/region-orchard-3.png") as &[u8],
            include_bytes!("../assets/regions/region-orchard-4.png") as &[u8],
        ],
    ),
];
