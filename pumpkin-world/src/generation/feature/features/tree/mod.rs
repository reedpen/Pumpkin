use decorator::TreeDecorator;
use foliage::FoliagePlacer;
use pumpkin_data::block_properties::{BlockProperties, OakLeavesLikeProperties};
use pumpkin_data::{BlockDirection, BlockId, BlockState, tag};
use pumpkin_util::{math::position::BlockPos, random::RandomGenerator};
use root::RootPlacer;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

use trunk::TrunkPlacer;

use crate::generation::proto_chunk::GenerationCache;
use crate::generation::{block_state_provider::BlockStateProvider, feature::size::FeatureSize};
use crate::world::WorldPortalExt;

pub mod decorator;
pub mod foliage;
pub mod root;
pub mod trunk;

pub struct TreeFeature {
    pub trunk_provider: BlockStateProvider,
    pub trunk_placer: TrunkPlacer,
    pub foliage_provider: BlockStateProvider,
    pub foliage_placer: FoliagePlacer,
    pub minimum_size: FeatureSize,
    pub ignore_vines: bool,
    pub decorators: Vec<TreeDecorator>,
    pub below_trunk_provider: BlockStateProvider,
    pub root_placer: Option<RootPlacer>,
}

pub struct TreeNode {
    center: BlockPos,
    foliage_radius: i32,
    giant_trunk: bool,
}

fn leaf_distance_layers(
    log_positions: &[BlockPos],
    foliage_positions: &[BlockPos],
) -> FxHashMap<BlockPos, u8> {
    const MAX_DISTANCE: u8 = 7;

    let foliage = foliage_positions.iter().copied().collect::<FxHashSet<_>>();
    let mut distances = foliage_positions
        .iter()
        .copied()
        .map(|position| (position, MAX_DISTANCE))
        .collect::<FxHashMap<_, _>>();
    let mut queue = VecDeque::new();

    for log_position in log_positions {
        for direction in BlockDirection::all() {
            let position = log_position.offset(direction.to_offset());
            if foliage.contains(&position) && distances[&position] > 1 {
                distances.insert(position, 1);
                queue.push_back((position, 1));
            }
        }
    }

    while let Some((position, distance)) = queue.pop_front() {
        if distance >= MAX_DISTANCE - 1 {
            continue;
        }

        let next_distance = distance + 1;
        for direction in BlockDirection::all() {
            let neighbor = position.offset(direction.to_offset());
            if foliage.contains(&neighbor) && distances[&neighbor] > next_distance {
                distances.insert(neighbor, next_distance);
                queue.push_back((neighbor, next_distance));
            }
        }
    }

    distances
}

fn update_leaf_distances<T: GenerationCache>(
    chunk: &mut T,
    log_positions: &[BlockPos],
    foliage_positions: &[BlockPos],
) {
    for (position, distance) in leaf_distance_layers(log_positions, foliage_positions) {
        let state_id = GenerationCache::get_block_state(chunk, &position.0);
        let block = state_id.to_block();
        if !block.id.has_tag(tag::Block::MINECRAFT_LEAVES) {
            continue;
        }

        let mut properties = OakLeavesLikeProperties::from_state_id(state_id, block);
        if properties.distance != distance {
            properties.distance = distance;
            chunk.set_block_state(&position.0, properties.to_state_id(block).to_state());
        }
    }
}

impl TreeFeature {
    #[expect(clippy::too_many_arguments)]
    pub fn generate<T: GenerationCache>(
        &self,
        block_registry: &dyn WorldPortalExt,
        chunk: &mut T,
        min_y: i8,
        height: u16,
        feature_name: pumpkin_data::placed_feature::PlacedFeature, // This placed feature
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        let (log_positions, root_positions, foliage_positions) = self.generate_main(
            block_registry,
            chunk,
            min_y,
            height,
            feature_name,
            random,
            pos,
        );

        update_leaf_distances(chunk, &log_positions, &foliage_positions);

        for decorator in &self.decorators {
            decorator.generate(
                chunk,
                block_registry,
                random,
                &root_positions,
                &log_positions,
                &foliage_positions,
            );
        }
        true
    }

    pub fn can_replace_or_log(state: &BlockState, id: BlockId) -> bool {
        Self::can_replace(state, id) || id.has_tag(tag::Block::MINECRAFT_LOGS)
    }

    pub fn is_air_or_leaves(state: &BlockState, id: BlockId) -> bool {
        state.is_air() || id.has_tag(tag::Block::MINECRAFT_LEAVES)
    }

    pub fn can_replace(state: &BlockState, id: BlockId) -> bool {
        state.is_air() || id.has_tag(tag::Block::MINECRAFT_REPLACEABLE_BY_TREES)
    }

    #[expect(clippy::too_many_arguments)]
    fn generate_main<T: GenerationCache>(
        &self,
        block_registry: &dyn WorldPortalExt,
        chunk: &mut T,
        _min_y: i8,
        _height: u16,
        _feature_name: pumpkin_data::placed_feature::PlacedFeature, // This placed feature
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> (Vec<BlockPos>, Vec<BlockPos>, Vec<BlockPos>) {
        let height = self.trunk_placer.get_height(random);

        let trunk_start = self
            .root_placer
            .as_ref()
            .map_or(pos, |placer| placer.trunk_offset(pos, random));

        let clipped_height = self.minimum_size.min_clipped_height;
        let top = self.get_top(height, chunk, trunk_start);
        if top < height && top < clipped_height.map_or(u32::MAX, |h| h as u32) {
            return (vec![], vec![], vec![]);
        }

        let root_positions = if let Some(placer) = &self.root_placer {
            match placer.generate(chunk, block_registry, random, pos, trunk_start) {
                Some(positions) => positions,
                None => return (vec![], vec![], vec![]),
            }
        } else {
            Vec::new()
        };

        let trunk_state = self.trunk_provider.get(random, pos, chunk, block_registry);

        let (nodes, logs) = self.trunk_placer.generate(
            block_registry,
            top,
            trunk_start,
            chunk,
            random,
            &self.below_trunk_provider,
            trunk_state,
        );

        let foliage_height = self
            .foliage_placer
            .r#type
            .get_random_height(random, height as i32);
        let base_height = height as i32 - foliage_height;
        let foliage_radius = self.foliage_placer.get_random_radius(random, base_height);
        let foliage_state = self
            .foliage_provider
            .get(random, pos, chunk, block_registry);
        let mut foliage_positions = Vec::new();
        for node in nodes {
            foliage_positions.extend(self.foliage_placer.generate(
                chunk,
                random,
                &node,
                foliage_height,
                foliage_radius,
                foliage_state,
            ));
        }
        (logs, root_positions, foliage_positions)
    }

    fn get_top<T: GenerationCache>(&self, height: u32, chunk: &T, init_pos: BlockPos) -> u32 {
        for y in 0..=height + 1 {
            let j = self.minimum_size.r#type.get_radius(height, y as i32);
            for x in -j..=j {
                for z in -j..=j {
                    let pos = BlockPos(init_pos.0.add_raw(x, y as i32, z));
                    let rstate = GenerationCache::get_block_state(chunk, &pos.0);
                    let block = rstate.to_block_id();
                    if Self::can_replace_or_log(rstate.to_state(), block)
                        && (self.ignore_vines || block != BlockId::VINE)
                    {
                        continue;
                    }
                    return y.saturating_sub(2);
                }
            }
        }
        height
    }
}

#[cfg(test)]
mod tests {
    use pumpkin_util::math::position::BlockPos;

    use super::leaf_distance_layers;

    #[test]
    fn leaf_distances_propagate_from_logs_and_stop_at_seven() {
        let log = BlockPos::new(0, 0, 0);
        let leaves = (1..=8).map(|x| BlockPos::new(x, 0, 0)).collect::<Vec<_>>();

        let distances = leaf_distance_layers(&[log], &leaves);

        for (index, position) in leaves.iter().enumerate() {
            assert_eq!(
                distances.get(position),
                Some(&u8::try_from(index + 1).unwrap().min(7))
            );
        }
    }

    #[test]
    fn diagonal_leaves_do_not_count_as_neighbors() {
        let log = BlockPos::new(0, 0, 0);
        let diagonal_leaf = BlockPos::new(1, 1, 0);

        let distances = leaf_distance_layers(&[log], &[diagonal_leaf]);

        assert_eq!(distances.get(&diagonal_leaf), Some(&7));
    }
}
