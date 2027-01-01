#pragma once

#include <stdint.h>

#ifdef _WIN32
#define MMD_ANIM_BULLET_API __declspec(dllexport)
#else
#define MMD_ANIM_BULLET_API
#endif

typedef struct mmd_anim_bullet_world mmd_anim_bullet_world;

typedef enum mmd_anim_bullet_status {
    MMD_ANIM_BULLET_OK = 0,
    MMD_ANIM_BULLET_NULL_POINTER = 1,
    MMD_ANIM_BULLET_INVALID_ARGUMENT = 2,
    MMD_ANIM_BULLET_INTERNAL_ERROR = 3,
} mmd_anim_bullet_status;

typedef enum mmd_anim_bullet_shape_type {
    MMD_ANIM_BULLET_SHAPE_SPHERE = 0,
    MMD_ANIM_BULLET_SHAPE_BOX = 1,
    MMD_ANIM_BULLET_SHAPE_CAPSULE = 2,
    MMD_ANIM_BULLET_SHAPE_GROUND = 3, /* Sabi: solid below shape_size[0] */
} mmd_anim_bullet_shape_type;

typedef struct mmd_anim_bullet_rigidbody_desc {
    int32_t shape_type;
    float shape_size[3];
    float position[3];
    float rotation_euler[3];
    float mass;
    float linear_damping;
    float angular_damping;
    float friction;
    float restitution;
    uint16_t collision_group;
    uint16_t collision_mask;
} mmd_anim_bullet_rigidbody_desc;

typedef struct mmd_anim_bullet_6dof_spring_joint_desc {
    int32_t rigidbody_index_a;
    int32_t rigidbody_index_b;
    float position[3];
    float rotation_euler[3];
    float translation_lower_limit[3];
    float translation_upper_limit[3];
    float rotation_lower_limit[3];
    float rotation_upper_limit[3];
    float spring_translation_factor[3];
    float spring_rotation_factor[3];
} mmd_anim_bullet_6dof_spring_joint_desc;

typedef struct mmd_anim_bullet_contact_point {
    int32_t rigidbody_index_a;
    int32_t rigidbody_index_b;
    float distance;
    float position_world_on_a[3];
    float position_world_on_b[3];
    float normal_world_on_b[3];
} mmd_anim_bullet_contact_point;

// Sabi: soft bodies, as PMX Editor builds them from the fields of PMX 2.1.
enum {
    MMD_ANIM_BULLET_SOFT_BENDING_LINKS = 1,
    MMD_ANIM_BULLET_SOFT_CLUSTERS = 2,
    MMD_ANIM_BULLET_SOFT_MIXED_LINKS = 4,
};

typedef struct mmd_anim_bullet_soft_body_settings {
    uint16_t collision_group;
    uint16_t collision_mask;
    int32_t flags;
    int32_t bending_distance;
    int32_t cluster_count;
    float total_mass;
    float margin;
    // 0 - 4: V_Point, V_TwoSided, V_OneSided, F_TwoSided, F_OneSided.
    int32_t aero_model;
    // kVCF, kDP, kDG, kLF, kPR, kVC, kDF, kMT, kCHR, kKHR, kSHR, kAHR,
    // kSRHR_CL, kSKHR_CL, kSSHR_CL, kSR_SPLT_CL, kSK_SPLT_CL, kSS_SPLT_CL.
    float config[18];
    // Velocities, positions, drift, clusters.
    int32_t iterations[4];
    // kLST, kAST, kVST of the bending links.
    float stiffness[3];
} mmd_anim_bullet_soft_body_settings;

typedef struct mmd_anim_bullet_soft_body_desc {
    mmd_anim_bullet_soft_body_settings settings;
    // A rope joins its nodes one after another and has no faces.
    int32_t rope;
    const float *positions;
    int32_t node_count;
    const int32_t *indices;
    int32_t index_count;
    const int32_t *pins;
    int32_t pin_count;
    // Pairs: a node and a rigid body.
    const int32_t *anchors;
    int32_t anchor_count;
} mmd_anim_bullet_soft_body_desc;

typedef struct mmd_anim_bullet_soft_body_counts {
    int32_t nodes;
    int32_t links;
    int32_t bending_links;
    int32_t faces;
    int32_t clusters;
    int32_t pins;
    int32_t anchors;
    // The numbers ran away, and the body is out of the world until its nodes are set.
    int32_t broken;
} mmd_anim_bullet_soft_body_counts;

#ifdef __cplusplus
extern "C" {
#endif

MMD_ANIM_BULLET_API uint32_t mmd_anim_bullet_get_version(void);
MMD_ANIM_BULLET_API const char *mmd_anim_bullet_get_last_error(void);

MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_create(mmd_anim_bullet_world **out_world);
MMD_ANIM_BULLET_API void
mmd_anim_bullet_world_destroy(mmd_anim_bullet_world *world);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_reset(mmd_anim_bullet_world *world);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_settle_to_current(mmd_anim_bullet_world *world);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_step(
    mmd_anim_bullet_world *world,
    float delta_time,
    int32_t max_sub_steps,
    float fixed_substep_seconds);

MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_add_rigidbody(
    mmd_anim_bullet_world *world,
    const mmd_anim_bullet_rigidbody_desc *desc,
    int32_t *out_index);
MMD_ANIM_BULLET_API int32_t
mmd_anim_bullet_world_get_rigidbody_count(const mmd_anim_bullet_world *world);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_get_rigidbody_transform(
    const mmd_anim_bullet_world *world,
    int32_t index,
    float out_position[3],
    float out_rotation_xyzw[4]);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_set_rigidbody_transform(
    mmd_anim_bullet_world *world,
    int32_t index,
    const float position[3],
    const float rotation_xyzw[4]);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_add_6dof_spring_joint(
    mmd_anim_bullet_world *world,
    const mmd_anim_bullet_6dof_spring_joint_desc *desc,
    int32_t *out_index);
MMD_ANIM_BULLET_API int32_t
mmd_anim_bullet_world_get_constraint_count(const mmd_anim_bullet_world *world);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_collect_contacts(
    const mmd_anim_bullet_world *world,
    mmd_anim_bullet_contact_point *out_contacts,
    int32_t capacity,
    int32_t *out_count);

MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_get_gravity(
    const mmd_anim_bullet_world *world,
    float out_gravity_xyz[3]);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_set_gravity(
    mmd_anim_bullet_world *world,
    const float gravity_xyz[3]);
// Sabi: joints of every kind of PMX 2.1, as PMX Editor builds them. `kind` is the number in the file.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_add_editor_joint(
    mmd_anim_bullet_world *world,
    int32_t kind,
    const mmd_anim_bullet_6dof_spring_joint_desc *desc,
    int32_t *out_index);
// Sabi: impulse morphs of PMX 2.1.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_push_rigidbody(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t local,
    const float impulse[3],
    const float torque[3]);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_stop_rigidbody(
    mmd_anim_bullet_world *world,
    int32_t index);
// Sabi: velocities, so that a body goes on moving in a rebuilt world.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_get_rigidbody_velocity(
    const mmd_anim_bullet_world *world,
    int32_t index,
    float out_linear[3],
    float out_angular[3]);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_set_rigidbody_velocity(
    mmd_anim_bullet_world *world,
    int32_t index,
    const float linear[3],
    const float angular[3]);
// Sabi: a world that takes soft bodies besides the rigid ones.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_create_soft(mmd_anim_bullet_world **out_world);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_add_soft_body(
    mmd_anim_bullet_world *world,
    const mmd_anim_bullet_soft_body_desc *desc,
    int32_t *out_index);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_get_soft_body_counts(
    const mmd_anim_bullet_world *world,
    int32_t index,
    mmd_anim_bullet_soft_body_counts *out_counts);
// What Bullet itself holds: the settings are read from its objects.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_get_soft_body_settings(
    const mmd_anim_bullet_world *world,
    int32_t index,
    mmd_anim_bullet_soft_body_settings *out_settings);
// Three floats for each node; an output that is not needed may be null.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_get_soft_body_nodes(
    const mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node_count,
    float *out_positions,
    float *out_normals,
    float *out_velocities);
// Puts every node to its place; null velocities stop them. A broken body comes back.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_set_soft_body_nodes(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node_count,
    const float *positions,
    const float *velocities);
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_move_soft_body_node(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node,
    const float position[3]);
// Adds to the velocity of a node.
MMD_ANIM_BULLET_API mmd_anim_bullet_status
mmd_anim_bullet_world_push_soft_body_node(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node,
    const float velocity[3]);

#ifdef __cplusplus
}
#endif
