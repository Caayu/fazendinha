//! Character looks of Vale Verde's villagers, built on the shared layered humanoid. Colours come
//! from each villager's definition in the simulation; silhouettes (hair style, hat, build,
//! height, apron, beard) are what tells them apart at a glance.

use fazendinha_wasm::npcs::{NPCS, NPC_COUNT};

use super::humanoid::{Bottom, HairStyle, Hat, Look};

fn base(id: usize) -> Look {
    let d = &NPCS[id.min(NPC_COUNT - 1)];
    Look {
        skin: d.skin_color & 0xFF_FFFF,
        hair: d.hair_color & 0xFF_FFFF,
        eyes: 0x2E2438,
        hair_style: HairStyle::Neat,
        hat: Hat::None,
        hat_color: 0,
        hat_band: d.accent_color & 0xFF_FFFF,
        shirt: d.outfit_color & 0xFF_FFFF,
        rolled_sleeves: false,
        bottom: Bottom::Pants,
        bottom_color: 0x4A4A5A,
        apron: None,
        boots: 0x5A3A2A,
        scarf: None,
        beard: None,
        lashes: false,
        build: 1.0,
        height: 0.0,
        glasses: false,
        bag_strap: None,
    }
}

/// Look of villager `id` (index into `NPCS`).
pub fn npc_look(id: usize) -> Look {
    let mut l = base(id);
    match NPCS[id.min(NPC_COUNT - 1)].name {
        "Karen" => {
            // Shopkeeper's daughter: long golden hair, plum top, dark skirt and ankle boots.
            l.hair_style = HairStyle::Long;
            l.bottom = Bottom::Skirt;
            l.bottom_color = 0x393457;
            l.boots = 0x4A2E3A;
            l.lashes = true;
            l.build = 0.9;
            l.height = 1.0;
        }
        "Ann" => {
            // Inn cook: high ponytail, blue shirt with rolled sleeves, mustard apron.
            l.hair_style = HairStyle::Ponytail;
            l.shirt = 0x3E6CB5;
            l.rolled_sleeves = true;
            l.apron = Some(0xD99B26);
            l.bottom_color = 0x6A4A3A;
            l.hat_band = 0xF4E8D1;
            l.lashes = true;
            l.build = 0.92;
            l.height = -1.0;
        }
        "Popuri" => {
            // Flower girl: pink bob, pink dress with a white pinafore, the shortest of all.
            l.hair_style = HairStyle::Bob;
            l.bottom = Bottom::Dress;
            l.bottom_color = 0xE84A7F;
            l.apron = Some(0xFFF3F6);
            l.boots = 0x9A4A5A;
            l.lashes = true;
            l.build = 0.86;
            l.height = -2.5;
        }
        "Cliff" => {
            // Traveller: low tail, green tunic, satchel strap across the chest, tall.
            l.hair_style = HairStyle::LowTail;
            l.bag_strap = Some(0xC79D63);
            l.bottom_color = 0x5A4632;
            l.boots = 0x6A4A2E;
            l.height = 2.0;
        }
        "Gray" => {
            // Smith's apprentice: work cap, blue jacket, sooty trousers.
            l.hat = Hat::Cap;
            l.hat_color = 0x3D5278;
            l.hat_band = 0xCC3E3E;
            l.bottom_color = 0x45454F;
            l.rolled_sleeves = true;
            l.height = 1.0;
        }
        "Jeff" => {
            // Seed-shop keeper: neat hair, green shirt, cream shop apron, small glasses.
            l.apron = Some(0xF4E8D1);
            l.bottom_color = 0x5A4A3A;
            l.glasses = true;
            l.build = 1.04;
        }
        "Barley" => {
            // Old rancher: white hair and beard, brown vest, mustard neckerchief.
            l.hair_style = HairStyle::Balding;
            l.beard = Some(0xD9DCE0);
            l.scarf = Some(0xE6C15A);
            l.bottom_color = 0x5E4A3A;
            l.build = 1.06;
            l.height = -1.5;
        }
        "Saibara" => {
            // Master smith: grey beard, dark shirt, rust leather apron, broad and short.
            l.hair_style = HairStyle::Balding;
            l.beard = Some(0xC8CCD4);
            l.apron = Some(0xB85233);
            l.rolled_sleeves = true;
            l.bottom_color = 0x3E3A44;
            l.build = 1.12;
            l.height = -2.0;
        }
        "Doug" => {
            // Innkeeper: red shirt, white apron, chestnut beard, the broadest build.
            l.beard = Some(0x8F4B2B);
            l.apron = Some(0xF5EFE6);
            l.rolled_sleeves = true;
            l.bottom_color = 0x4E3E34;
            l.build = 1.16;
            l.height = 1.0;
        }
        _ => {}
    }
    l
}
