use std::ffi::CStr;
use std::ptr::{self, NonNull};

use glam::{Mat4, Quat, Vec3};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("Bullet backend error: {message}")]
pub struct BulletError {
    message: String,
}

impl BulletError {
    fn last() -> Self {
        let message = unsafe {
            let ptr = ffi::mmd_anim_bullet_get_last_error();
            if ptr.is_null() {
                "unknown Bullet error".to_owned()
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        Self { message }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RigidBodyHandle(i32);

impl RigidBodyHandle {
    pub fn index(self) -> i32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConstraintHandle(i32);

impl ConstraintHandle {
    pub fn index(self) -> i32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RigidBodyShape {
    Sphere { radius: f32 },
    Box { half_extents: [f32; 3] },
    Capsule { radius: f32, height: f32 },
    /// Sabi: everything below the height is solid. Only for bodies that do not move.
    Ground { height: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigidBodyDesc {
    pub shape: RigidBodyShape,
    pub position: [f32; 3],
    pub rotation_euler: [f32; 3],
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub friction: f32,
    pub restitution: f32,
    pub collision_group: u16,
    pub collision_mask: u16,
}

impl RigidBodyDesc {
    pub fn dynamic_sphere(radius: f32, position: [f32; 3], mass: f32) -> Self {
        Self {
            shape: RigidBodyShape::Sphere { radius },
            position,
            rotation_euler: [0.0; 3],
            mass,
            linear_damping: 0.0,
            angular_damping: 0.0,
            friction: 0.5,
            restitution: 0.0,
            collision_group: 0,
            collision_mask: 0xffff,
        }
    }

    fn to_ffi(self) -> ffi::RigidBodyDesc {
        let (shape_type, shape_size) = match self.shape {
            RigidBodyShape::Sphere { radius } => (ffi::SHAPE_SPHERE, [radius, 0.0, 0.0]),
            RigidBodyShape::Box { half_extents } => (ffi::SHAPE_BOX, half_extents),
            RigidBodyShape::Capsule { radius, height } => {
                (ffi::SHAPE_CAPSULE, [radius, height, 0.0])
            }
            RigidBodyShape::Ground { height } => (ffi::SHAPE_GROUND, [height, 0.0, 0.0]),
        };

        ffi::RigidBodyDesc {
            shape_type,
            shape_size,
            position: self.position,
            rotation_euler: self.rotation_euler,
            mass: self.mass,
            linear_damping: self.linear_damping,
            angular_damping: self.angular_damping,
            friction: self.friction,
            restitution: self.restitution,
            collision_group: self.collision_group,
            collision_mask: self.collision_mask,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SixDofSpringJointDesc {
    pub rigidbody_a: RigidBodyHandle,
    pub rigidbody_b: RigidBodyHandle,
    pub position: [f32; 3],
    pub rotation_euler: [f32; 3],
    pub translation_lower_limit: [f32; 3],
    pub translation_upper_limit: [f32; 3],
    pub rotation_lower_limit: [f32; 3],
    pub rotation_upper_limit: [f32; 3],
    pub spring_translation_factor: [f32; 3],
    pub spring_rotation_factor: [f32; 3],
}

impl SixDofSpringJointDesc {
    pub fn locked(
        rigidbody_a: RigidBodyHandle,
        rigidbody_b: RigidBodyHandle,
        position: [f32; 3],
    ) -> Self {
        Self {
            rigidbody_a,
            rigidbody_b,
            position,
            rotation_euler: [0.0; 3],
            translation_lower_limit: [0.0; 3],
            translation_upper_limit: [0.0; 3],
            rotation_lower_limit: [0.0; 3],
            rotation_upper_limit: [0.0; 3],
            spring_translation_factor: [0.0; 3],
            spring_rotation_factor: [0.0; 3],
        }
    }

    fn to_ffi(self) -> ffi::SixDofSpringJointDesc {
        ffi::SixDofSpringJointDesc {
            rigidbody_index_a: self.rigidbody_a.0,
            rigidbody_index_b: self.rigidbody_b.0,
            position: self.position,
            rotation_euler: self.rotation_euler,
            translation_lower_limit: self.translation_lower_limit,
            translation_upper_limit: self.translation_upper_limit,
            rotation_lower_limit: self.rotation_lower_limit,
            rotation_upper_limit: self.rotation_upper_limit,
            spring_translation_factor: self.spring_translation_factor,
            spring_rotation_factor: self.spring_rotation_factor,
        }
    }
}

/// Sabi: a soft body of a world made by [`BulletWorld::new_soft`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoftBodyHandle(i32);

/// Sabi: the fields of a soft body of PMX 2.1. What is not a finite number becomes the default of Bullet, and there are at most a hundred iterations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftBodySettings {
    pub collision_group: u16,
    pub collision_mask: u16,
    /// Links between nodes this many edges away from each other.
    pub bending_distance: Option<i32>,
    /// Collide by clusters; zero makes one of every face.
    pub clusters: Option<i32>,
    /// Shuffle the links once more when all of them are made.
    pub mixed_links: bool,
    pub total_mass: f32,
    pub margin: f32,
    /// `V_Point`, `V_TwoSided`, `V_OneSided`, `F_TwoSided`, `F_OneSided`.
    pub aero_model: i32,
    /// `kVCF`, `kDP`, `kDG`, `kLF`, `kPR`, `kVC`, `kDF`, `kMT`, `kCHR`, `kKHR`, `kSHR`, `kAHR`, and for the
    /// clusters `kSRHR`, `kSKHR`, `kSSHR`, `kSR_SPLT`, `kSK_SPLT`, `kSS_SPLT`.
    pub config: [f32; 18],
    /// Velocities, positions, drift, clusters.
    pub iterations: [i32; 4],
    /// `kLST`, `kAST`, `kVST` of the bending links.
    pub stiffness: [f32; 3],
}

/// Sabi: a soft body to build. Its links are measured in the places given here.
#[derive(Clone, Copy, Debug)]
pub struct SoftBodyDesc<'a> {
    pub settings: SoftBodySettings,
    /// A rope joins its nodes one after another and has no faces.
    pub rope: bool,
    pub positions: &'a [[f32; 3]],
    pub faces: &'a [[i32; 3]],
    /// Nodes that stay where they are put.
    pub pins: &'a [i32],
    pub anchors: &'a [(i32, RigidBodyHandle)],
}

/// Sabi: what a soft body was made of.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoftBodyCounts {
    pub nodes: i32,
    pub links: i32,
    pub bending_links: i32,
    pub faces: i32,
    pub clusters: i32,
    pub pins: i32,
    pub anchors: i32,
    broken: i32,
}

impl SoftBodyCounts {
    /// The numbers ran away, and the body is out of the world until its nodes are set.
    pub fn is_broken(&self) -> bool {
        self.broken != 0
    }
}

/// Sabi: the nodes of a soft body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoftBodyNodes {
    pub positions: Vec<[f32; 3]>,
    /// Zero where a node has no faces.
    pub normals: Vec<[f32; 3]>,
    pub velocities: Vec<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: [f32; 3],
    pub rotation_xyzw: [f32; 4],
}

impl Transform {
    pub const IDENTITY: Self = Self {
        position: [0.0; 3],
        rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
    };

    pub fn from_translation(position: [f32; 3]) -> Self {
        Self {
            position,
            rotation_xyzw: Self::IDENTITY.rotation_xyzw,
        }
    }

    pub fn to_mat4(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_xyzw(
                self.rotation_xyzw[0],
                self.rotation_xyzw[1],
                self.rotation_xyzw[2],
                self.rotation_xyzw[3],
            ),
            Vec3::from_array(self.position),
        )
    }

    pub fn from_mat4(matrix: Mat4) -> Self {
        let (_scale, rotation, translation) = matrix.to_scale_rotation_translation();
        Self {
            position: translation.to_array(),
            rotation_xyzw: rotation.to_array(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactPoint {
    pub rigidbody_a: RigidBodyHandle,
    pub rigidbody_b: RigidBodyHandle,
    pub distance: f32,
    pub position_world_on_a: [f32; 3],
    pub position_world_on_b: [f32; 3],
    pub normal_world_on_b: [f32; 3],
}

pub struct BulletWorld {
    raw: NonNull<ffi::World>,
}

impl BulletWorld {
    pub fn new() -> Result<Self, BulletError> {
        let mut raw = ptr::null_mut();
        check(unsafe { ffi::mmd_anim_bullet_world_create(&mut raw) })?;
        let raw = NonNull::new(raw).ok_or_else(BulletError::last)?;
        Ok(Self { raw })
    }

    /// Sabi: a world that takes soft bodies besides the rigid ones.
    pub fn new_soft() -> Result<Self, BulletError> {
        let mut raw = ptr::null_mut();
        check(unsafe { ffi::mmd_anim_bullet_world_create_soft(&mut raw) })?;
        let raw = NonNull::new(raw).ok_or_else(BulletError::last)?;
        Ok(Self { raw })
    }

    pub fn reset(&mut self) -> Result<(), BulletError> {
        check(unsafe { ffi::mmd_anim_bullet_world_reset(self.raw.as_ptr()) })
    }

    pub fn settle_to_current(&mut self) -> Result<(), BulletError> {
        check(unsafe { ffi::mmd_anim_bullet_world_settle_to_current(self.raw.as_ptr()) })
    }

    pub fn step(&mut self, delta_time: f32, max_sub_steps: i32) -> Result<(), BulletError> {
        self.step_with_fixed_substep(delta_time, max_sub_steps, 1.0 / 120.0)
    }

    pub fn step_with_fixed_substep(
        &mut self,
        delta_time: f32,
        max_sub_steps: i32,
        fixed_substep_seconds: f32,
    ) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_step(
                self.raw.as_ptr(),
                delta_time,
                max_sub_steps,
                fixed_substep_seconds,
            )
        })
    }

    pub fn add_rigidbody(&mut self, desc: RigidBodyDesc) -> Result<RigidBodyHandle, BulletError> {
        let ffi_desc = desc.to_ffi();
        let mut index = -1;
        check(unsafe {
            ffi::mmd_anim_bullet_world_add_rigidbody(self.raw.as_ptr(), &ffi_desc, &mut index)
        })?;
        Ok(RigidBodyHandle(index))
    }

    pub fn rigidbody_count(&self) -> Result<usize, BulletError> {
        let count = unsafe { ffi::mmd_anim_bullet_world_get_rigidbody_count(self.raw.as_ptr()) };
        if count < 0 {
            return Err(BulletError::last());
        }
        Ok(count as usize)
    }

    pub fn add_6dof_spring_joint(
        &mut self,
        desc: SixDofSpringJointDesc,
    ) -> Result<ConstraintHandle, BulletError> {
        let ffi_desc = desc.to_ffi();
        let mut index = -1;
        check(unsafe {
            ffi::mmd_anim_bullet_world_add_6dof_spring_joint(
                self.raw.as_ptr(),
                &ffi_desc,
                &mut index,
            )
        })?;
        Ok(ConstraintHandle(index))
    }

    /// Sabi: add a joint of any kind of PMX 2.1 the way PMX Editor does. `kind` is the number in the file.
    pub fn add_editor_joint(
        &mut self,
        kind: u8,
        desc: SixDofSpringJointDesc,
    ) -> Result<ConstraintHandle, BulletError> {
        let ffi_desc = desc.to_ffi();
        let mut index = -1;
        check(unsafe {
            ffi::mmd_anim_bullet_world_add_editor_joint(
                self.raw.as_ptr(),
                i32::from(kind),
                &ffi_desc,
                &mut index,
            )
        })?;
        Ok(ConstraintHandle(index))
    }

    pub fn constraint_count(&self) -> Result<usize, BulletError> {
        let count = unsafe { ffi::mmd_anim_bullet_world_get_constraint_count(self.raw.as_ptr()) };
        if count < 0 {
            return Err(BulletError::last());
        }
        Ok(count as usize)
    }

    /// Return the current solver pose, without graphics MotionState interpolation.
    pub fn rigidbody_transform(&self, handle: RigidBodyHandle) -> Result<Transform, BulletError> {
        let mut position = [0.0; 3];
        let mut rotation_xyzw = [0.0; 4];
        check(unsafe {
            ffi::mmd_anim_bullet_world_get_rigidbody_transform(
                self.raw.as_ptr(),
                handle.0,
                position.as_mut_ptr(),
                rotation_xyzw.as_mut_ptr(),
            )
        })?;
        Ok(Transform {
            position,
            rotation_xyzw,
        })
    }

    pub fn set_rigidbody_transform(
        &mut self,
        handle: RigidBodyHandle,
        transform: Transform,
    ) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_set_rigidbody_transform(
                self.raw.as_ptr(),
                handle.0,
                transform.position.as_ptr(),
                transform.rotation_xyzw.as_ptr(),
            )
        })
    }

    pub fn contact_points(&self) -> Result<Vec<ContactPoint>, BulletError> {
        let mut count = 0;
        check(unsafe {
            ffi::mmd_anim_bullet_world_collect_contacts(
                self.raw.as_ptr(),
                ptr::null_mut(),
                0,
                &mut count,
            )
        })?;
        if count <= 0 {
            return Ok(Vec::new());
        }

        let mut contacts = vec![ffi::ContactPoint::default(); count as usize];
        let mut written = 0;
        check(unsafe {
            ffi::mmd_anim_bullet_world_collect_contacts(
                self.raw.as_ptr(),
                contacts.as_mut_ptr(),
                contacts.len() as i32,
                &mut written,
            )
        })?;
        contacts.truncate(written.max(0) as usize);
        Ok(contacts
            .into_iter()
            .map(|contact| ContactPoint {
                rigidbody_a: RigidBodyHandle(contact.rigidbody_index_a),
                rigidbody_b: RigidBodyHandle(contact.rigidbody_index_b),
                distance: contact.distance,
                position_world_on_a: contact.position_world_on_a,
                position_world_on_b: contact.position_world_on_b,
                normal_world_on_b: contact.normal_world_on_b,
            })
            .collect())
    }

    pub fn gravity(&self) -> Result<[f32; 3], BulletError> {
        let mut gravity = [0.0f32; 3];
        check(unsafe {
            ffi::mmd_anim_bullet_world_get_gravity(self.raw.as_ptr(), gravity.as_mut_ptr())
        })?;
        Ok(gravity)
    }

    pub fn set_gravity(&mut self, gravity: [f32; 3]) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_set_gravity(self.raw.as_ptr(), gravity.as_ptr())
        })
    }

    /// Sabi: add an impulse and a torque impulse, in the world axes or in those of the body.
    pub fn push_rigidbody(
        &mut self,
        handle: RigidBodyHandle,
        local: bool,
        impulse: [f32; 3],
        torque: [f32; 3],
    ) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_push_rigidbody(
                self.raw.as_ptr(),
                handle.0,
                i32::from(local),
                impulse.as_ptr(),
                torque.as_ptr(),
            )
        })
    }

    /// Sabi: take away the velocities and forces of a body.
    pub fn stop_rigidbody(&mut self, handle: RigidBodyHandle) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_stop_rigidbody(self.raw.as_ptr(), handle.0)
        })
    }

    /// Sabi: the linear and the angular velocity of a body.
    pub fn rigidbody_velocity(&self, handle: RigidBodyHandle) -> Result<[[f32; 3]; 2], BulletError> {
        let (mut linear, mut angular) = ([0.0; 3], [0.0; 3]);
        check(unsafe {
            ffi::mmd_anim_bullet_world_get_rigidbody_velocity(
                self.raw.as_ptr(),
                handle.0,
                linear.as_mut_ptr(),
                angular.as_mut_ptr(),
            )
        })?;
        Ok([linear, angular])
    }

    /// Sabi: let a body go on with the velocities it had in another world.
    pub fn set_rigidbody_velocity(
        &mut self,
        handle: RigidBodyHandle,
        linear: [f32; 3],
        angular: [f32; 3],
    ) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_set_rigidbody_velocity(
                self.raw.as_ptr(),
                handle.0,
                linear.as_ptr(),
                angular.as_ptr(),
            )
        })
    }

    /// Sabi: add a soft body. Anchors tie its nodes to where the rigid bodies are now.
    pub fn add_soft_body(&mut self, desc: &SoftBodyDesc<'_>) -> Result<SoftBodyHandle, BulletError> {
        let length = |length: usize| {
            i32::try_from(length).map_err(|_| BulletError {
                message: "the soft body is too big".to_owned(),
            })
        };
        let from = &desc.settings;
        let anchors: Vec<[i32; 2]> = desc.anchors.iter().map(|(node, body)| [*node, body.0]).collect();
        let ffi_desc = ffi::SoftBodyDesc {
            settings: ffi::SoftBodySettings {
                collision_group: from.collision_group,
                collision_mask: from.collision_mask,
                flags: i32::from(from.bending_distance.is_some()) * ffi::SOFT_BENDING_LINKS
                    + i32::from(from.clusters.is_some()) * ffi::SOFT_CLUSTERS
                    + i32::from(from.mixed_links) * ffi::SOFT_MIXED_LINKS,
                bending_distance: from.bending_distance.unwrap_or(0),
                cluster_count: from.clusters.unwrap_or(0),
                total_mass: from.total_mass,
                margin: from.margin,
                aero_model: from.aero_model,
                config: from.config,
                iterations: from.iterations,
                stiffness: from.stiffness,
            },
            rope: i32::from(desc.rope),
            positions: desc.positions.as_ptr().cast(),
            node_count: length(desc.positions.len())?,
            indices: desc.faces.as_ptr().cast(),
            index_count: length(desc.faces.len().saturating_mul(3))?,
            pins: desc.pins.as_ptr(),
            pin_count: length(desc.pins.len())?,
            anchors: anchors.as_ptr().cast(),
            anchor_count: length(anchors.len())?,
        };
        let mut index = -1;
        check(unsafe {
            ffi::mmd_anim_bullet_world_add_soft_body(self.raw.as_ptr(), &ffi_desc, &mut index)
        })?;
        Ok(SoftBodyHandle(index))
    }

    pub fn soft_body_counts(&self, handle: SoftBodyHandle) -> Result<SoftBodyCounts, BulletError> {
        let mut counts = SoftBodyCounts::default();
        check(unsafe {
            ffi::mmd_anim_bullet_world_get_soft_body_counts(self.raw.as_ptr(), handle.0, &mut counts)
        })?;
        Ok(counts)
    }

    /// Sabi: the settings as Bullet holds them. The mass is without the pinned nodes, `mixed_links` is not
    /// kept, and the distance of the bending links is given as 0.
    pub fn soft_body_settings(&self, handle: SoftBodyHandle) -> Result<SoftBodySettings, BulletError> {
        let mut read = ffi::SoftBodySettings::default();
        check(unsafe {
            ffi::mmd_anim_bullet_world_get_soft_body_settings(self.raw.as_ptr(), handle.0, &mut read)
        })?;
        Ok(SoftBodySettings {
            collision_group: read.collision_group,
            collision_mask: read.collision_mask,
            bending_distance: (read.flags & ffi::SOFT_BENDING_LINKS != 0).then_some(read.bending_distance),
            clusters: (read.flags & ffi::SOFT_CLUSTERS != 0).then_some(read.cluster_count),
            mixed_links: false,
            total_mass: read.total_mass,
            margin: read.margin,
            aero_model: read.aero_model,
            config: read.config,
            iterations: read.iterations,
            stiffness: read.stiffness,
        })
    }

    pub fn soft_body_nodes(&self, handle: SoftBodyHandle) -> Result<SoftBodyNodes, BulletError> {
        let count = self.soft_body_counts(handle)?.nodes;
        let empty = || vec![[0.0f32; 3]; count.max(0) as usize];
        let mut nodes = SoftBodyNodes { positions: empty(), normals: empty(), velocities: empty() };
        check(unsafe {
            ffi::mmd_anim_bullet_world_get_soft_body_nodes(
                self.raw.as_ptr(),
                handle.0,
                count,
                nodes.positions.as_mut_ptr().cast(),
                nodes.normals.as_mut_ptr().cast(),
                nodes.velocities.as_mut_ptr().cast(),
            )
        })?;
        Ok(nodes)
    }

    /// Sabi: put every node to its place. Without velocities they stand still. A broken body comes back.
    pub fn set_soft_body_nodes(
        &mut self,
        handle: SoftBodyHandle,
        positions: &[[f32; 3]],
        velocities: Option<&[[f32; 3]]>,
    ) -> Result<(), BulletError> {
        if velocities.is_some_and(|v| v.len() != positions.len()) {
            return Err(BulletError { message: "a velocity is needed for each node".to_owned() });
        }
        check(unsafe {
            ffi::mmd_anim_bullet_world_set_soft_body_nodes(
                self.raw.as_ptr(),
                handle.0,
                i32::try_from(positions.len()).unwrap_or(-1),
                positions.as_ptr().cast(),
                velocities.map_or(ptr::null(), |v| v.as_ptr().cast()),
            )
        })
    }

    /// Sabi: move one node, as PMX Editor moves the pinned ones.
    pub fn move_soft_body_node(
        &mut self,
        handle: SoftBodyHandle,
        node: i32,
        position: [f32; 3],
    ) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_move_soft_body_node(self.raw.as_ptr(), handle.0, node, position.as_ptr())
        })
    }

    /// Sabi: add to the velocity of one node.
    pub fn push_soft_body_node(
        &mut self,
        handle: SoftBodyHandle,
        node: i32,
        velocity: [f32; 3],
    ) -> Result<(), BulletError> {
        check(unsafe {
            ffi::mmd_anim_bullet_world_push_soft_body_node(self.raw.as_ptr(), handle.0, node, velocity.as_ptr())
        })
    }
}

impl Drop for BulletWorld {
    fn drop(&mut self) {
        unsafe {
            ffi::mmd_anim_bullet_world_destroy(self.raw.as_ptr());
        }
    }
}

fn check(status: i32) -> Result<(), BulletError> {
    if status == ffi::STATUS_OK {
        Ok(())
    } else {
        Err(BulletError::last())
    }
}

mod ffi {
    use std::ffi::c_char;

    pub enum World {}

    pub const STATUS_OK: i32 = 0;
    pub const SHAPE_SPHERE: i32 = 0;
    pub const SHAPE_BOX: i32 = 1;
    pub const SHAPE_CAPSULE: i32 = 2;
    pub const SHAPE_GROUND: i32 = 3;

    #[repr(C)]
    pub struct RigidBodyDesc {
        pub shape_type: i32,
        pub shape_size: [f32; 3],
        pub position: [f32; 3],
        pub rotation_euler: [f32; 3],
        pub mass: f32,
        pub linear_damping: f32,
        pub angular_damping: f32,
        pub friction: f32,
        pub restitution: f32,
        pub collision_group: u16,
        pub collision_mask: u16,
    }

    #[repr(C)]
    pub struct SixDofSpringJointDesc {
        pub rigidbody_index_a: i32,
        pub rigidbody_index_b: i32,
        pub position: [f32; 3],
        pub rotation_euler: [f32; 3],
        pub translation_lower_limit: [f32; 3],
        pub translation_upper_limit: [f32; 3],
        pub rotation_lower_limit: [f32; 3],
        pub rotation_upper_limit: [f32; 3],
        pub spring_translation_factor: [f32; 3],
        pub spring_rotation_factor: [f32; 3],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct ContactPoint {
        pub rigidbody_index_a: i32,
        pub rigidbody_index_b: i32,
        pub distance: f32,
        pub position_world_on_a: [f32; 3],
        pub position_world_on_b: [f32; 3],
        pub normal_world_on_b: [f32; 3],
    }

    pub const SOFT_BENDING_LINKS: i32 = 1;
    pub const SOFT_CLUSTERS: i32 = 2;
    pub const SOFT_MIXED_LINKS: i32 = 4;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct SoftBodySettings {
        pub collision_group: u16,
        pub collision_mask: u16,
        pub flags: i32,
        pub bending_distance: i32,
        pub cluster_count: i32,
        pub total_mass: f32,
        pub margin: f32,
        pub aero_model: i32,
        pub config: [f32; 18],
        pub iterations: [i32; 4],
        pub stiffness: [f32; 3],
    }

    #[repr(C)]
    pub struct SoftBodyDesc {
        pub settings: SoftBodySettings,
        pub rope: i32,
        pub positions: *const f32,
        pub node_count: i32,
        pub indices: *const i32,
        pub index_count: i32,
        pub pins: *const i32,
        pub pin_count: i32,
        pub anchors: *const i32,
        pub anchor_count: i32,
    }

    unsafe extern "C" {
        pub fn mmd_anim_bullet_world_create_soft(out_world: *mut *mut World) -> i32;
        pub fn mmd_anim_bullet_world_add_soft_body(
            world: *mut World,
            desc: *const SoftBodyDesc,
            out_index: *mut i32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_get_soft_body_counts(
            world: *const World,
            index: i32,
            out_counts: *mut super::SoftBodyCounts,
        ) -> i32;
        pub fn mmd_anim_bullet_world_get_soft_body_settings(
            world: *const World,
            index: i32,
            out_settings: *mut SoftBodySettings,
        ) -> i32;
        pub fn mmd_anim_bullet_world_get_soft_body_nodes(
            world: *const World,
            index: i32,
            node_count: i32,
            out_positions: *mut f32,
            out_normals: *mut f32,
            out_velocities: *mut f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_set_soft_body_nodes(
            world: *mut World,
            index: i32,
            node_count: i32,
            positions: *const f32,
            velocities: *const f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_move_soft_body_node(
            world: *mut World,
            index: i32,
            node: i32,
            position: *const f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_push_soft_body_node(
            world: *mut World,
            index: i32,
            node: i32,
            velocity: *const f32,
        ) -> i32;
        pub fn mmd_anim_bullet_get_last_error() -> *const c_char;
        pub fn mmd_anim_bullet_world_create(out_world: *mut *mut World) -> i32;
        pub fn mmd_anim_bullet_world_destroy(world: *mut World);
        pub fn mmd_anim_bullet_world_reset(world: *mut World) -> i32;
        pub fn mmd_anim_bullet_world_settle_to_current(world: *mut World) -> i32;
        pub fn mmd_anim_bullet_world_step(
            world: *mut World,
            delta_time: f32,
            max_sub_steps: i32,
            fixed_substep_seconds: f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_add_rigidbody(
            world: *mut World,
            desc: *const RigidBodyDesc,
            out_index: *mut i32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_get_rigidbody_count(world: *const World) -> i32;
        pub fn mmd_anim_bullet_world_get_rigidbody_transform(
            world: *const World,
            index: i32,
            out_position: *mut f32,
            out_rotation_xyzw: *mut f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_set_rigidbody_transform(
            world: *mut World,
            index: i32,
            position: *const f32,
            rotation_xyzw: *const f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_add_6dof_spring_joint(
            world: *mut World,
            desc: *const SixDofSpringJointDesc,
            out_index: *mut i32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_add_editor_joint(
            world: *mut World,
            kind: i32,
            desc: *const SixDofSpringJointDesc,
            out_index: *mut i32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_get_constraint_count(world: *const World) -> i32;
        pub fn mmd_anim_bullet_world_collect_contacts(
            world: *const World,
            out_contacts: *mut ContactPoint,
            capacity: i32,
            out_count: *mut i32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_get_gravity(
            world: *const World,
            out_gravity_xyz: *mut f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_set_gravity(world: *mut World, gravity_xyz: *const f32)
        -> i32;
        pub fn mmd_anim_bullet_world_push_rigidbody(
            world: *mut World,
            index: i32,
            local: i32,
            impulse: *const f32,
            torque: *const f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_stop_rigidbody(world: *mut World, index: i32) -> i32;
        pub fn mmd_anim_bullet_world_get_rigidbody_velocity(
            world: *const World,
            index: i32,
            out_linear: *mut f32,
            out_angular: *mut f32,
        ) -> i32;
        pub fn mmd_anim_bullet_world_set_rigidbody_velocity(
            world: *mut World,
            index: i32,
            linear: *const f32,
            angular: *const f32,
        ) -> i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_rigidbody_falls_under_mmd_gravity() {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        let before = world.rigidbody_transform(body).unwrap();
        world.step(1.0 / 30.0, 10).unwrap();
        let after = world.rigidbody_transform(body).unwrap();

        assert_eq!(world.rigidbody_count().unwrap(), 1);
        assert!(
            after.position[1] < before.position[1],
            "expected y to decrease: before={before:?}, after={after:?}"
        );
    }

    fn assert_current_step_readback(substeps_per_frame: u32) {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 10.0, 0.0], 1.0))
            .unwrap();
        let h = 1.0 / 120.0;
        for frame in 1..=4 {
            world
                .step_with_fixed_substep(
                    h * substeps_per_frame as f32,
                    substeps_per_frame as i32,
                    h,
                )
                .unwrap();
            let n = (frame * substeps_per_frame) as f32;
            // Unconstrained, zero-damping semi-implicit Euler free fall.
            // A MotionState interpolated one substep behind fails this oracle.
            let expected_y = 10.0 - 98.0 * h * h * n * (n + 1.0) / 2.0;
            let actual = world.rigidbody_transform(body).unwrap();
            assert!(
                (actual.position[1] - expected_y).abs() < 2.0e-5,
                "frame={frame}, substeps={substeps_per_frame}: expected current y={expected_y}, got {actual:?}"
            );
        }
    }

    #[test]
    fn rigidbody_readback_is_current_after_one_substep() {
        assert_current_step_readback(1);
    }

    #[test]
    fn rigidbody_readback_is_current_at_30_fps() {
        assert_current_step_readback(4);
    }

    #[test]
    fn kinematic_readback_preserves_authored_pose_and_reset() {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 10.0, 0.0], 0.0))
            .unwrap();
        let initial = world.rigidbody_transform(body).unwrap();
        let target = Transform {
            position: [2.0, 12.0, -3.0],
            rotation_xyzw: [0.0, 0.0, 1.0, 0.0],
        };
        world.set_rigidbody_transform(body, target).unwrap();
        assert_eq!(world.rigidbody_transform(body).unwrap(), target);
        world.step(1.0 / 30.0, 4).unwrap();
        assert_eq!(world.rigidbody_transform(body).unwrap(), target);
        world.reset().unwrap();
        assert_eq!(world.rigidbody_transform(body).unwrap(), initial);
    }

    #[test]
    fn rigidbody_readback_rejects_invalid_handle() {
        let mut world = BulletWorld::new().unwrap();
        world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 10.0, 0.0], 1.0))
            .unwrap();
        assert!(world.rigidbody_transform(RigidBodyHandle(-1)).is_err());
        assert!(world.rigidbody_transform(RigidBodyHandle(1)).is_err());
    }

    #[test]
    fn custom_fixed_substep_is_used_by_bullet() {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        for _ in 0..2 {
            world
                .step_with_fixed_substep(1.0 / 60.0, 1, 1.0 / 60.0)
                .unwrap();
        }
        let after = world.rigidbody_transform(body).unwrap();

        assert!(
            after.position[1] < 9.999,
            "1/60 fixed step should consume the full interval: {after:?}"
        );
    }

    #[test]
    fn reset_restores_initial_transform() {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        world.step(1.0 / 10.0, 10).unwrap();
        world.reset().unwrap();
        let transform = world.rigidbody_transform(body).unwrap();

        assert!((transform.position[1] - 10.0).abs() < 1.0e-4);
    }

    #[test]
    fn locked_6dof_joint_constrains_dynamic_body() {
        let mut world = BulletWorld::new().unwrap();
        let anchor = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 10.0, 0.0], 0.0))
            .unwrap();
        let bob = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 8.0, 0.0], 1.0))
            .unwrap();

        let joint = world
            .add_6dof_spring_joint(SixDofSpringJointDesc::locked(anchor, bob, [0.0, 9.0, 0.0]))
            .unwrap();
        world.step(0.5, 60).unwrap();
        let bob_after = world.rigidbody_transform(bob).unwrap();

        assert_eq!(joint.index(), 0);
        assert_eq!(world.constraint_count().unwrap(), 1);
        assert!(
            bob_after.position[1] > 6.0,
            "expected locked joint to prevent free fall: bob_after={bob_after:?}"
        );
    }

    #[test]
    fn unity_parity_dynamic_body_rests_on_static_floor() {
        let mut world = BulletWorld::new().unwrap();
        let _floor = world
            .add_rigidbody(RigidBodyDesc {
                shape: RigidBodyShape::Box {
                    half_extents: [20.0, 1.0, 20.0],
                },
                position: [0.0, 0.0, 0.0],
                rotation_euler: [0.0; 3],
                mass: 0.0,
                linear_damping: 0.0,
                angular_damping: 0.0,
                friction: 0.5,
                restitution: 0.0,
                collision_group: 0,
                collision_mask: 0xffff,
            })
            .unwrap();
        let sphere = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        for _ in 0..180 {
            world.step(1.0 / 60.0, 2).unwrap();
        }
        let sphere_y = world.rigidbody_transform(sphere).unwrap().position[1];
        eprintln!("rust floor sphere_y {sphere_y}");

        assert!(sphere_y > 1.0, "sphere fell through floor: y={sphere_y}");
        assert!(
            sphere_y < 9.0,
            "sphere did not fall meaningfully: y={sphere_y}"
        );
    }

    #[test]
    fn contact_points_report_resting_body_contact() {
        let mut world = BulletWorld::new().unwrap();
        let _floor = world
            .add_rigidbody(RigidBodyDesc {
                shape: RigidBodyShape::Box {
                    half_extents: [20.0, 1.0, 20.0],
                },
                position: [0.0, 0.0, 0.0],
                rotation_euler: [0.0; 3],
                mass: 0.0,
                linear_damping: 0.0,
                angular_damping: 0.0,
                friction: 0.5,
                restitution: 0.0,
                collision_group: 0,
                collision_mask: 0xffff,
            })
            .unwrap();
        let sphere = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        for _ in 0..180 {
            world.step(1.0 / 60.0, 2).unwrap();
        }

        let contacts = world.contact_points().unwrap();
        assert!(
            contacts
                .iter()
                .any(|contact| { contact.rigidbody_a == sphere || contact.rigidbody_b == sphere }),
            "expected contact involving resting sphere: {contacts:?}"
        );
    }

    #[test]
    fn unity_parity_kinematic_floor_drags_resting_dynamic_body() {
        let mut world = BulletWorld::new().unwrap();
        let floor = world
            .add_rigidbody(RigidBodyDesc {
                shape: RigidBodyShape::Box {
                    half_extents: [50.0, 1.0, 50.0],
                },
                position: [0.0, -1.0, 0.0],
                rotation_euler: [0.0; 3],
                mass: 0.0,
                linear_damping: 0.0,
                angular_damping: 0.0,
                friction: 1.0,
                restitution: 0.0,
                collision_group: 0,
                collision_mask: 0xffff,
            })
            .unwrap();
        let block = world
            .add_rigidbody(RigidBodyDesc {
                shape: RigidBodyShape::Box {
                    half_extents: [1.0, 1.0, 1.0],
                },
                position: [0.0, 3.0, 0.0],
                rotation_euler: [0.0; 3],
                mass: 1.0,
                linear_damping: 0.0,
                angular_damping: 0.0,
                friction: 1.0,
                restitution: 0.0,
                collision_group: 0,
                collision_mask: 0xffff,
            })
            .unwrap();

        for _ in 0..60 {
            world.step(1.0 / 60.0, 2).unwrap();
        }
        let resting_x = world.rigidbody_transform(block).unwrap().position[0];

        let mut floor_x = 0.0;
        for _ in 0..60 {
            floor_x += 0.25;
            world
                .set_rigidbody_transform(
                    floor,
                    Transform {
                        position: [floor_x, -1.0, 0.0],
                        rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
                    },
                )
                .unwrap();
            world.step(1.0 / 60.0, 2).unwrap();
        }

        let block_after = world.rigidbody_transform(block).unwrap();
        eprintln!(
            "rust drag dx block_y {} {}",
            block_after.position[0] - resting_x,
            block_after.position[1]
        );
        assert!(
            block_after.position[1] > -1.0,
            "block fell through floor: {block_after:?}"
        );
        assert!(
            block_after.position[0] - resting_x > 1.0,
            "kinematic floor did not drag block: resting_x={resting_x}, after={block_after:?}"
        );
    }

    #[test]
    fn unity_parity_kinematic_anchor_drags_jointed_dynamic_body() {
        let mut world = BulletWorld::new().unwrap();
        let anchor = world
            .add_rigidbody(RigidBodyDesc {
                shape: RigidBodyShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                position: [0.0, 10.0, 0.0],
                rotation_euler: [0.0; 3],
                mass: 0.0,
                linear_damping: 0.0,
                angular_damping: 0.0,
                friction: 0.5,
                restitution: 0.0,
                collision_group: 0,
                collision_mask: 0xffff,
            })
            .unwrap();
        let hair = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(0.5, [0.0, 8.0, 0.0], 1.0))
            .unwrap();
        world
            .add_6dof_spring_joint(SixDofSpringJointDesc {
                rigidbody_a: anchor,
                rigidbody_b: hair,
                position: [0.0, 9.0, 0.0],
                rotation_euler: [0.0; 3],
                translation_lower_limit: [0.0; 3],
                translation_upper_limit: [0.0; 3],
                rotation_lower_limit: [-std::f32::consts::PI; 3],
                rotation_upper_limit: [std::f32::consts::PI; 3],
                spring_translation_factor: [0.0; 3],
                spring_rotation_factor: [0.0; 3],
            })
            .unwrap();

        for _ in 0..60 {
            world.step(1.0 / 60.0, 2).unwrap();
        }
        let rest_x = world.rigidbody_transform(hair).unwrap().position[0];

        let mut anchor_x = 0.0;
        for _ in 0..80 {
            anchor_x += 0.25;
            world
                .set_rigidbody_transform(
                    anchor,
                    Transform {
                        position: [anchor_x, 10.0, 0.0],
                        rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
                    },
                )
                .unwrap();
            world.step(1.0 / 60.0, 2).unwrap();
        }

        let dragged = world.rigidbody_transform(hair).unwrap();
        eprintln!(
            "rust anchor dx hair_y {} {}",
            dragged.position[0] - rest_x,
            dragged.position[1]
        );
        assert!(
            dragged.position[1] > 0.0,
            "joint did not hold dynamic body: {dragged:?}"
        );
        assert!(
            dragged.position[0] - rest_x > 5.0,
            "jointed dynamic body did not follow anchor: rest_x={rest_x}, dragged={dragged:?}"
        );
    }

    #[test]
    fn settle_to_current_keeps_teleported_body_stable_until_stepped() {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        world
            .set_rigidbody_transform(
                body,
                Transform {
                    position: [0.0, 20.0, 0.0],
                    rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
                },
            )
            .unwrap();
        world.settle_to_current().unwrap();
        let settled = world.rigidbody_transform(body).unwrap();

        assert!((settled.position[1] - 20.0).abs() < 1.0e-4);
    }

    #[test]
    fn gravity_defaults_to_mmd_convention() {
        let world = BulletWorld::new().unwrap();
        let gravity = world.gravity().unwrap();
        assert!((gravity[0]).abs() < 1.0e-4);
        assert!((gravity[1] - (-98.0)).abs() < 1.0e-4);
        assert!((gravity[2]).abs() < 1.0e-4);
    }

    #[test]
    fn set_gravity_changes_simulation() {
        let mut world = BulletWorld::new().unwrap();
        let body = world
            .add_rigidbody(RigidBodyDesc::dynamic_sphere(1.0, [0.0, 10.0, 0.0], 1.0))
            .unwrap();

        world.set_gravity([0.0, 98.0, 0.0]).unwrap();
        world.step(1.0 / 30.0, 10).unwrap();
        let after = world.rigidbody_transform(body).unwrap();

        assert!(
            after.position[1] > 10.0,
            "expected upward gravity to push body up: {after:?}"
        );
        let gravity = world.gravity().unwrap();
        assert!((gravity[1] - 98.0).abs() < 1.0e-4);
    }

    #[test]
    fn set_gravity_rejects_nan() {
        let mut world = BulletWorld::new().unwrap();
        let result = world.set_gravity([f32::NAN, -9.8, 0.0]);
        assert!(result.is_err());
    }
}
