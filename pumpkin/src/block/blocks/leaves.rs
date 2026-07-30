use crate::block::{
    BlockBehaviour, BlockFuture, GetStateForNeighborUpdateArgs, OnPlaceArgs, OnScheduledTickArgs,
};
use pumpkin_data::block_properties::{BlockProperties, OakLeavesLikeProperties};
use pumpkin_data::fluid::Fluid;
use pumpkin_data::{BlockDirection, BlockStateId, tag};
use pumpkin_macros::pumpkin_block_from_tag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::{BlockAccessor, BlockFlags};

const MAX_DISTANCE: u8 = 7;

#[pumpkin_block_from_tag("minecraft:leaves")]
pub struct LeavesBlock;

impl BlockBehaviour for LeavesBlock {
    fn on_place<'a>(&'a self, args: OnPlaceArgs<'a>) -> BlockFuture<'a, BlockStateId> {
        Box::pin(async move {
            let mut properties = OakLeavesLikeProperties::default(args.block);
            properties.distance = calculate_leaf_distance(args.world, args.position);
            properties.persistent = true;
            properties.waterlogged = args.replacing.water_source();
            properties.to_state_id(args.block)
        })
    }

    fn get_state_for_neighbor_update<'a>(
        &'a self,
        args: GetStateForNeighborUpdateArgs<'a>,
    ) -> BlockFuture<'a, BlockStateId> {
        Box::pin(async move {
            let properties = OakLeavesLikeProperties::from_state_id(args.state_id, args.block);
            if properties.waterlogged {
                args.world.schedule_fluid_tick(
                    &Fluid::WATER,
                    *args.position,
                    Fluid::WATER.flow_speed as u8,
                    TickPriority::Normal,
                );
            }

            if neighbor_leaf_distance(args.neighbor_state_id) + 1 != properties.distance {
                args.world
                    .schedule_block_tick(args.block, *args.position, 1, TickPriority::Normal);
            }

            args.state_id
        })
    }

    fn on_scheduled_tick<'a>(&'a self, args: OnScheduledTickArgs<'a>) -> BlockFuture<'a, ()> {
        Box::pin(async move {
            let state_id = args.world.get_block_state_id(args.position);
            let block = state_id.to_block();
            if !block.id.has_tag(tag::Block::MINECRAFT_LEAVES) {
                return;
            }

            let distance = calculate_leaf_distance(args.world.as_ref(), args.position);
            let new_state_id = with_leaf_distance(state_id, distance);
            if new_state_id != state_id {
                args.world
                    .set_block_state(args.position, new_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
            }
        })
    }
}

fn neighbor_leaf_distance(state_id: BlockStateId) -> u8 {
    let block = state_id.to_block();
    if block.id.has_tag(tag::Block::MINECRAFT_LOGS) {
        0
    } else if block.id.has_tag(tag::Block::MINECRAFT_LEAVES) {
        OakLeavesLikeProperties::from_state_id(state_id, block).distance
    } else {
        MAX_DISTANCE
    }
}

fn calculate_leaf_distance(world: &dyn BlockAccessor, position: &BlockPos) -> u8 {
    BlockDirection::all()
        .into_iter()
        .map(|direction| {
            neighbor_leaf_distance(
                world.get_block_state_id(&position.offset(direction.to_offset())),
            )
        })
        .min()
        .unwrap_or(MAX_DISTANCE)
        .saturating_add(1)
        .min(MAX_DISTANCE)
}

fn with_leaf_distance(state_id: BlockStateId, distance: u8) -> BlockStateId {
    let block = state_id.to_block();
    let mut properties = OakLeavesLikeProperties::from_state_id(state_id, block);
    properties.distance = distance;
    properties.to_state_id(block)
}

#[cfg(test)]
mod tests {
    use pumpkin_data::block_properties::{BlockProperties, OakLeavesLikeProperties};
    use pumpkin_data::{Block, BlockStateId};

    use super::{neighbor_leaf_distance, with_leaf_distance};

    #[test]
    fn logs_are_distance_zero() {
        assert_eq!(neighbor_leaf_distance(Block::OAK_LOG.default_state.id), 0);
    }

    #[test]
    fn leaves_contribute_their_current_distance() {
        let mut properties = OakLeavesLikeProperties::default(&Block::OAK_LEAVES);
        properties.distance = 3;

        assert_eq!(
            neighbor_leaf_distance(properties.to_state_id(&Block::OAK_LEAVES)),
            3
        );
    }

    #[test]
    fn unrelated_blocks_are_maximum_distance() {
        assert_eq!(neighbor_leaf_distance(BlockStateId::AIR), 7);
        assert_eq!(neighbor_leaf_distance(Block::STONE.default_state.id), 7);
    }

    #[test]
    fn changing_distance_preserves_other_leaf_properties() {
        let mut properties = OakLeavesLikeProperties::default(&Block::OAK_LEAVES);
        properties.distance = 7;
        properties.persistent = true;
        properties.waterlogged = true;

        let changed = with_leaf_distance(properties.to_state_id(&Block::OAK_LEAVES), 2);
        let changed_properties =
            OakLeavesLikeProperties::from_state_id(changed, &Block::OAK_LEAVES);

        assert_eq!(changed_properties.distance, 2);
        assert!(changed_properties.persistent);
        assert!(changed_properties.waterlogged);
    }
}
