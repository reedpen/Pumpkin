use std::sync::{
    Arc,
    atomic::{AtomicI32, Ordering},
};

use pumpkin_data::{damage::DamageType, entity::EntityType};

use crate::entity::EntityBase;

pub(super) const MAX_WATER_BREATHING_AIR: i32 = 300;
const DRY_OUT_DAMAGE: f32 = 2.0;
const DRY_OUT_AIR_THRESHOLD: i32 = -20;

pub(super) struct WaterBreathingAir {
    air_supply: AtomicI32,
}

impl Default for WaterBreathingAir {
    fn default() -> Self {
        Self {
            air_supply: AtomicI32::new(MAX_WATER_BREATHING_AIR),
        }
    }
}

impl WaterBreathingAir {
    pub(super) async fn tick(&self, caller: &Arc<dyn EntityBase>) {
        let entity = caller.get_entity();
        let Some(living_entity) = caller.get_living_entity() else {
            return;
        };

        if !uses_water_breathing_air(entity.entity_type)
            || living_entity.dead.load(Ordering::Relaxed)
            || living_entity.health.load() <= 0.0
        {
            return;
        }

        let (air_supply, should_dry_out) = next_water_breathing_air(
            self.air_supply.load(Ordering::Relaxed),
            entity.touching_water.load(Ordering::Relaxed),
        );
        self.air_supply.store(air_supply, Ordering::Relaxed);

        if should_dry_out {
            caller
                .damage(caller.as_ref(), DRY_OUT_DAMAGE, DamageType::DRY_OUT)
                .await;
        }
    }
}

pub(super) const fn next_water_breathing_air(air_supply: i32, touching_water: bool) -> (i32, bool) {
    if touching_water {
        return (MAX_WATER_BREATHING_AIR, false);
    }

    let air_supply = air_supply.saturating_sub(1);
    if air_supply == DRY_OUT_AIR_THRESHOLD {
        (0, true)
    } else {
        (air_supply, false)
    }
}

pub(super) fn uses_water_breathing_air(entity_type: &EntityType) -> bool {
    matches!(
        entity_type.resource_name,
        "cod" | "glow_squid" | "pufferfish" | "salmon" | "squid" | "tadpole" | "tropical_fish"
    )
}

#[cfg(test)]
mod tests {
    use pumpkin_data::entity::EntityType;

    use super::{MAX_WATER_BREATHING_AIR, next_water_breathing_air, uses_water_breathing_air};

    #[test]
    fn water_breathing_air_counts_down_and_damages_every_twenty_ticks() {
        assert_eq!(
            next_water_breathing_air(MAX_WATER_BREATHING_AIR, false),
            (MAX_WATER_BREATHING_AIR - 1, false)
        );
        assert_eq!(next_water_breathing_air(-19, false), (0, true));
        assert_eq!(next_water_breathing_air(0, false), (-1, false));
    }

    #[test]
    fn touching_water_restores_water_breathing_air() {
        assert_eq!(
            next_water_breathing_air(-19, true),
            (MAX_WATER_BREATHING_AIR, false)
        );
    }

    #[test]
    fn standard_water_breathers_match_vanilla_entity_hierarchy() {
        for entity_type in [
            &EntityType::COD,
            &EntityType::GLOW_SQUID,
            &EntityType::PUFFERFISH,
            &EntityType::SALMON,
            &EntityType::SQUID,
            &EntityType::TADPOLE,
            &EntityType::TROPICAL_FISH,
        ] {
            assert!(uses_water_breathing_air(entity_type));
        }

        for entity_type in [
            &EntityType::AXOLOTL,
            &EntityType::DOLPHIN,
            &EntityType::TURTLE,
        ] {
            assert!(!uses_water_breathing_air(entity_type));
        }
    }
}
