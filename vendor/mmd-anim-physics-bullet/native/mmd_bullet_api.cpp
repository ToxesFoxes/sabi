#include "mmd_bullet_api.h"

#include <btBulletDynamicsCommon.h>
#include <BulletSoftBody/btSoftBody.h>
#include <BulletSoftBody/btSoftBodyRigidBodyCollisionConfiguration.h>
#include <BulletSoftBody/btSoftRigidDynamicsWorld.h>

#include <algorithm>
#include <cmath>
#include <memory>
#include <string>
#include <unordered_set>
#include <vector>

thread_local std::string g_last_error;

struct RigidBodyEntry {
    std::unique_ptr<btCollisionShape> shape;
    std::unique_ptr<btDefaultMotionState> motion_state;
    std::unique_ptr<btRigidBody> body;
    btTransform initial_transform;
};

// Sabi: a soft body and what is needed to take it out of the world and back.
struct SoftBodyEntry {
    std::unique_ptr<btSoftBody> body;
    int group = 0;
    int mask = 0;
    int collisions = 0;
    btScalar pressure = 0;
    bool in_world = false;
};

class SoftWorld;

struct mmd_anim_bullet_world {
    std::unique_ptr<btDefaultCollisionConfiguration> collision_configuration;
    std::unique_ptr<btCollisionDispatcher> dispatcher;
    std::unique_ptr<btDbvtBroadphase> broadphase;
    std::unique_ptr<btSequentialImpulseConstraintSolver> solver;
    std::unique_ptr<btDiscreteDynamicsWorld> dynamics_world;
    std::vector<RigidBodyEntry> rigidbodies;
    std::vector<std::unique_ptr<btTypedConstraint>> constraints;
    // Sabi: the same object as dynamics_world when it was made for soft bodies.
    SoftWorld *soft_world = nullptr;
    std::vector<SoftBodyEntry> soft_bodies;
};

static mmd_anim_bullet_status fail(mmd_anim_bullet_status status, const char *message) {
    g_last_error = message;
    return status;
}

static btTransform make_transform(const float position[3], const float euler[3]) {
    btTransform transform;
    transform.setIdentity();
    transform.setOrigin(btVector3(position[0], position[1], position[2]));
    btQuaternion rotation;
    rotation.setEulerZYX(euler[2], euler[1], euler[0]);
    transform.setRotation(rotation);
    return transform;
}

static void set_vec3_limit(btGeneric6DofSpringConstraint &constraint, const float lower[3], const float upper[3]) {
    constraint.setLinearLowerLimit(btVector3(lower[0], lower[1], lower[2]));
    constraint.setLinearUpperLimit(btVector3(upper[0], upper[1], upper[2]));
}

static void set_angular_limit(btGeneric6DofSpringConstraint &constraint, const float lower[3], const float upper[3]) {
    constraint.setAngularLowerLimit(btVector3(lower[0], lower[1], lower[2]));
    constraint.setAngularUpperLimit(btVector3(upper[0], upper[1], upper[2]));
}

static void configure_spring_axis(btGeneric6DofSpringConstraint &constraint, int axis, float stiffness) {
    if (stiffness > 0.0f) {
        constraint.enableSpring(axis, true);
        constraint.setStiffness(axis, stiffness);
    }
}

static btCollisionShape *make_shape(const mmd_anim_bullet_rigidbody_desc &desc) {
    switch (desc.shape_type) {
    case MMD_ANIM_BULLET_SHAPE_SPHERE:
        return new btSphereShape(btMax(desc.shape_size[0], 0.0001f));
    case MMD_ANIM_BULLET_SHAPE_BOX:
    {
        auto box = std::make_unique<btBoxShape>(btVector3(
            btMax(desc.shape_size[0], 0.0001f),
            btMax(desc.shape_size[1], 0.0001f),
            btMax(desc.shape_size[2], 0.0001f)));
        // Sabi: the newer Bullet gives small boxes a thinner margin than 2.75, and they touch others elsewhere.
        box->setMargin(CONVEX_DISTANCE_MARGIN);
        return box.release();
    }
    case MMD_ANIM_BULLET_SHAPE_CAPSULE:
        return new btCapsuleShape(btMax(desc.shape_size[0], 0.0001f), btMax(desc.shape_size[1], 0.0001f));
    case MMD_ANIM_BULLET_SHAPE_GROUND:
        return new btStaticPlaneShape(btVector3(0.0f, 1.0f, 0.0f), desc.shape_size[0]);
    default:
        return nullptr;
    }
}

// ------------------------------------------------------------ Sabi: soft bodies

// Farther than this a node is lost: the lookup of distances to rigid bodies counts its cells in integers.
static const btScalar FARTHEST = btScalar(1.0e7);
static const int MOST_ITERATIONS = 100;
static const int MOST_CLUSTERS = 1024;
static const size_t MOST_BENDING_LINKS = 1000000;
static const size_t MOST_VISITS = 100000000;

static bool sane(const btVector3 &v, btScalar most) {
    // Written so that NaN fails.
    return btFabs(v.x()) <= most && btFabs(v.y()) <= most && btFabs(v.z()) <= most;
}

static bool sane(const btSoftBody &body) {
    for (int i = 0; i < body.m_nodes.size(); ++i) {
        const btSoftBody::Node &node = body.m_nodes[i];
        if (!sane(node.m_x, FARTHEST) || !sane(node.m_v, BT_LARGE_FLOAT)) {
            return false;
        }
    }
    return true;
}

class SoftWorld : public btSoftRigidDynamicsWorld {
public:
    using btSoftRigidDynamicsWorld::btSoftRigidDynamicsWorld;

protected:
    // Collisions come right after this, and there a node without a number would be looked up outside of an array.
    void predictUnconstraintMotion(btScalar time_step) override {
        btSoftRigidDynamicsWorld::predictUnconstraintMotion(time_step);
        for (int i = 0; i < getSoftBodyArray().size(); ++i) {
            btSoftBody &body = *getSoftBodyArray()[i];
            if (sane(body)) {
                continue;
            }
            body.m_cfg.collisions = 0;
            for (int n = 0; n < body.m_nodes.size(); ++n) {
                btSoftBody::Node &node = body.m_nodes[n];
                node.m_x = node.m_q;
                node.m_v.setZero();
                node.m_f.setZero();
            }
            body.updateBounds();
        }
    }
};

static void put_in(mmd_anim_bullet_world &world, SoftBodyEntry &entry) {
    if (!entry.in_world) {
        entry.body->m_cfg.collisions = entry.collisions;
        world.soft_world->addSoftBody(entry.body.get(), entry.group, entry.mask);
        entry.in_world = true;
    }
}

static void take_out(mmd_anim_bullet_world &world, SoftBodyEntry &entry) {
    if (entry.in_world) {
        world.soft_world->removeSoftBody(entry.body.get());
        entry.in_world = false;
    }
}

static btDbvtVolume face_volume(const btSoftBody::Face &face, btScalar margin) {
    const btVector3 *points[] = {&face.m_n[0]->m_x, &face.m_n[1]->m_x, &face.m_n[2]->m_x};
    btDbvtVolume volume = btDbvtVolume::FromPoints(points, 3);
    volume.Expand(btVector3(margin, margin, margin));
    return volume;
}

// The nodes have new places and velocities: everything that follows from them is brought in line.
static void nodes_were_set(mmd_anim_bullet_world &world, SoftBodyEntry &entry) {
    btSoftBody &body = *entry.body;
    const btScalar margin = body.getCollisionShape()->getMargin();
    for (int i = 0; i < body.m_nodes.size(); ++i) {
        btSoftBody::Node &node = body.m_nodes[i];
        node.m_q = node.m_x;
        node.m_f.setZero();
        ATTRIBUTE_ALIGNED16(btDbvtVolume) volume = btDbvtVolume::FromCR(node.m_x, margin);
        body.m_ndbvt.update(node.m_leaf, volume);
    }
    for (int i = 0; i < body.m_faces.size(); ++i) {
        btSoftBody::Face &face = body.m_faces[i];
        if (face.m_leaf) {
            ATTRIBUTE_ALIGNED16(btDbvtVolume) volume = face_volume(face, margin);
            body.m_fdbvt.update(face.m_leaf, volume);
        }
    }
    body.m_rcontacts.resize(0);
    body.m_scontacts.resize(0);
    body.updateNormals();
    body.updateBounds();
    put_in(world, entry);
}

// A step of a world with soft bodies. Whatever their numbers run into, the rigid ones go on.
static void step_soft(mmd_anim_bullet_world &world, float length, int32_t most, float substep) {
    struct Before {
        btTransform place;
        btVector3 move, turn;
    };
    std::vector<Before> before;
    before.reserve(world.rigidbodies.size());
    for (const auto &entry : world.rigidbodies) {
        before.push_back({entry.body->getWorldTransform(), entry.body->getLinearVelocity(), entry.body->getAngularVelocity()});
    }
    for (auto &entry : world.soft_bodies) {
        // The pressure is divided by the volume, and a flat cloth has none.
        if (entry.pressure != 0) {
            entry.body->m_cfg.kPR = btFabs(entry.body->getVolume()) > btScalar(1.0e-4) ? entry.pressure : 0;
        }
    }

    world.dynamics_world->stepSimulation(length, most, substep);
    world.soft_world->getWorldInfo().m_sparsesdf.GarbageCollect();

    bool broke = false;
    for (auto &entry : world.soft_bodies) {
        if (entry.in_world && (entry.body->m_cfg.collisions != entry.collisions || !sane(*entry.body))) {
            take_out(world, entry);
            broke = true;
        }
    }
    for (size_t i = 0; i < world.rigidbodies.size(); ++i) {
        btRigidBody &body = *world.rigidbodies[i].body;
        const btMatrix3x3 &basis = body.getWorldTransform().getBasis();
        const bool lost = !sane(body.getWorldTransform().getOrigin(), BT_LARGE_FLOAT) || !sane(basis[0], 2) ||
                          !sane(basis[1], 2) || !sane(basis[2], 2) || !sane(body.getLinearVelocity(), BT_LARGE_FLOAT) ||
                          !sane(body.getAngularVelocity(), BT_LARGE_FLOAT);
        if (!broke && !lost) {
            continue;
        }
        const btVector3 zero(0, 0, 0);
        body.setWorldTransform(before[i].place);
        body.setInterpolationWorldTransform(before[i].place);
        body.setLinearVelocity(broke ? before[i].move : zero);
        body.setAngularVelocity(broke ? before[i].turn : zero);
        body.setInterpolationLinearVelocity(body.getLinearVelocity());
        body.setInterpolationAngularVelocity(body.getAngularVelocity());
        body.clearForces();
        if (world.rigidbodies[i].motion_state) {
            world.rigidbodies[i].motion_state->setWorldTransform(before[i].place);
        }
    }
}

static btScalar within(float value, float least, float most, float otherwise) {
    return std::isfinite(value) ? std::min(std::max(value, least), most) : otherwise;
}

// PMX Editor passes the numbers as they are, past the bounds named in Bullet too: only what is not a
// number is replaced, and what is huge is cut. A body torn apart by such numbers is taken out of the world.
static btScalar number(float value, float otherwise) {
    return within(value, -1.0e6f, 1.0e6f, otherwise);
}

static void apply_settings(btSoftBody &body, const mmd_anim_bullet_soft_body_settings &from) {
    btSoftBody::Config &cfg = body.m_cfg;
    const float *k = from.config;
    static const btSoftBody::eAeroModel::_ MODELS[] = {
        btSoftBody::eAeroModel::V_Point, btSoftBody::eAeroModel::V_TwoSided, btSoftBody::eAeroModel::V_OneSided,
        btSoftBody::eAeroModel::F_TwoSided, btSoftBody::eAeroModel::F_OneSided};
    if (from.aero_model >= 0 && from.aero_model < 5) {
        cfg.aeromodel = MODELS[from.aero_model];
    }
    cfg.kVCF = number(k[0], cfg.kVCF);
    cfg.kDP = number(k[1], cfg.kDP);
    cfg.kDG = number(k[2], cfg.kDG);
    cfg.kLF = number(k[3], cfg.kLF);
    cfg.kPR = number(k[4], cfg.kPR);
    cfg.kVC = number(k[5], cfg.kVC);
    cfg.kDF = number(k[6], cfg.kDF);
    cfg.kMT = number(k[7], cfg.kMT);
    cfg.kCHR = number(k[8], cfg.kCHR);
    cfg.kKHR = number(k[9], cfg.kKHR);
    cfg.kSHR = number(k[10], cfg.kSHR);
    cfg.kAHR = number(k[11], cfg.kAHR);
    cfg.kSRHR_CL = number(k[12], cfg.kSRHR_CL);
    cfg.kSKHR_CL = number(k[13], cfg.kSKHR_CL);
    cfg.kSSHR_CL = number(k[14], cfg.kSSHR_CL);
    cfg.kSR_SPLT_CL = number(k[15], cfg.kSR_SPLT_CL);
    cfg.kSK_SPLT_CL = number(k[16], cfg.kSK_SPLT_CL);
    cfg.kSS_SPLT_CL = number(k[17], cfg.kSS_SPLT_CL);
    const auto count = [](int32_t value) { return std::min(std::max<int32_t>(value, 0), MOST_ITERATIONS); };
    cfg.viterations = count(from.iterations[0]);
    cfg.piterations = count(from.iterations[1]);
    cfg.diterations = count(from.iterations[2]);
    cfg.citerations = count(from.iterations[3]);
}

// btSoftBody::generateBendingConstraints, whose table of distances grows as the square of the nodes:
// the same links in the same order, found by walking from each node.
static void add_bending_links(btSoftBody &body, int distance, btSoftBody::Material *material) {
    if (distance < 2) {
        return;
    }
    const int count = body.m_nodes.size();
    std::vector<std::vector<int>> near(static_cast<size_t>(count));
    for (int i = 0; i < body.m_links.size(); ++i) {
        const int a = static_cast<int>(body.m_links[i].m_n[0] - &body.m_nodes[0]);
        const int b = static_cast<int>(body.m_links[i].m_n[1] - &body.m_nodes[0]);
        near[a].push_back(b);
        near[b].push_back(a);
    }
    std::vector<int> seen(static_cast<size_t>(count), -1), edge, next;
    size_t visits = 0, made = 0;
    for (int from = 0; from < count; ++from) {
        seen[from] = from;
        edge.assign(1, from);
        for (int way = 0; way < distance && !edge.empty(); ++way) {
            next.clear();
            for (int node : edge) {
                for (int other : near[node]) {
                    ++visits;
                    if (seen[other] != from) {
                        seen[other] = from;
                        next.push_back(other);
                    }
                }
            }
            edge.swap(next);
        }
        std::sort(edge.begin(), edge.end());
        for (int to : edge) {
            if (to > from) {
                body.appendLink(to, from, material);
                body.m_links[body.m_links.size() - 1].m_bbending = 1;
                ++made;
            }
        }
        if (made > MOST_BENDING_LINKS || visits > MOST_VISITS) {
            return;
        }
    }
}

static void add_clusters(btSoftBody &body, int count) {
    // Without a number Bullet makes a cluster of every face, and compares each with each.
    const int of_themselves = count > 0 ? count : body.m_faces.size();
    const int clusters = std::min(of_themselves, MOST_CLUSTERS);
    const bool by_face = count <= 0 && clusters == of_themselves;
    const double work = double(std::max(clusters, 1)) * body.m_nodes.size();
    body.generateClusters(by_face ? 0 : clusters, static_cast<int>(std::max(1.0, std::min(8192.0, 1.0e8 / work))));
    // Nodes in one point or on one line have no inverse inertia: such a cluster does not turn.
    for (int i = 0; i < body.m_clusters.size(); ++i) {
        btMatrix3x3 &inertia = body.m_clusters[i]->m_locii;
        if (!sane(inertia[0], btScalar(1.0e12)) || !sane(inertia[1], btScalar(1.0e12)) || !sane(inertia[2], btScalar(1.0e12))) {
            inertia.setValue(0, 0, 0, 0, 0, 0, 0, 0, 0);
        }
    }
    body.updateClusters();
}

static std::unique_ptr<btSoftBody> make_soft_body(mmd_anim_bullet_world &world, const mmd_anim_bullet_soft_body_desc &desc) {
    const mmd_anim_bullet_soft_body_settings &settings = desc.settings;
    const int count = desc.node_count;
    std::vector<btVector3> places;
    places.reserve(static_cast<size_t>(count));
    for (int i = 0; i < count; ++i) {
        places.emplace_back(desc.positions[i * 3], desc.positions[i * 3 + 1], desc.positions[i * 3 + 2]);
    }
    auto body = std::make_unique<btSoftBody>(&world.soft_world->getWorldInfo(), count, places.data(), nullptr);

    if (desc.rope) {
        for (int i = 1; i < count; ++i) {
            body->appendLink(i - 1, i);
        }
    } else {
        // btSoftBodyHelpers::CreateFromTriMesh, whose table of edges grows as the square of the nodes.
        std::unordered_set<uint64_t> edges;
        for (int i = 0; i + 2 < desc.index_count; i += 3) {
            const int32_t *face = desc.indices + i;
            for (int j = 2, k = 0; k < 3; j = k++) {
                const uint64_t low = static_cast<uint64_t>(std::min(face[j], face[k]));
                const uint64_t high = static_cast<uint64_t>(std::max(face[j], face[k]));
                if (low != high && edges.insert(high << 32 | low).second) {
                    body->appendLink(face[j], face[k]);
                }
            }
            body->appendFace(face[0], face[1], face[2]);
        }
        body->randomizeConstraints();
    }

    const float mass = settings.total_mass;
    body->setTotalMass(std::isfinite(mass) && mass > 0 ? within(mass, 1.0e-3f, 1.0e6f, 1) : 1);
    body->getCollisionShape()->setMargin(within(settings.margin, 0, 100, 0.25f));
    body->m_cfg.collisions |= btSoftBody::fCollision::VF_SS;
    apply_settings(*body, settings);

    btSoftBody::Material *material = body->appendMaterial();
    if (settings.flags & MMD_ANIM_BULLET_SOFT_BENDING_LINKS) {
        add_bending_links(*body, settings.bending_distance, material);
    }
    // In PMX Editor these three are only for the bending links: the edges of the mesh stay rigid.
    material->m_kLST = number(settings.stiffness[0], 1);
    material->m_kAST = number(settings.stiffness[1], 1);
    material->m_kVST = number(settings.stiffness[2], 1);
    if (settings.flags & MMD_ANIM_BULLET_SOFT_CLUSTERS) {
        add_clusters(*body, settings.cluster_count);
        body->m_cfg.collisions = btSoftBody::fCollision::CL_RS | btSoftBody::fCollision::CL_SS;
    }
    if (settings.flags & MMD_ANIM_BULLET_SOFT_MIXED_LINKS) {
        body->randomizeConstraints();
    }

    for (int i = 0; i < desc.pin_count; ++i) {
        if (desc.pins[i] >= 0 && desc.pins[i] < count) {
            body->setMass(desc.pins[i], 0);
        }
    }
    for (int i = 0; i < desc.anchor_count; ++i) {
        const int32_t node = desc.anchors[i * 2], rigid = desc.anchors[i * 2 + 1];
        if (node < 0 || node >= count || rigid < 0 || static_cast<size_t>(rigid) >= world.rigidbodies.size()) {
            continue;
        }
        btRigidBody *to = world.rigidbodies[static_cast<size_t>(rigid)].body.get();
        // Neither end would move, and the solver would divide by zero.
        if (body->m_nodes[node].m_im > 0 || to->getInvMass() > 0) {
            body->appendAnchor(node, to);
        }
    }
    // A link between two pinned nodes has nothing to do but divide by zero.
    int kept = 0;
    for (int i = 0; i < body->m_links.size(); ++i) {
        if (body->m_links[i].m_n[0]->m_im + body->m_links[i].m_n[1]->m_im > 0) {
            body->m_links[kept++] = body->m_links[i];
        }
    }
    body->m_links.resize(kept);
    if (body->m_cfg.viterations > 0) {
        kept = 0;
        for (int i = 0; i < body->m_links.size(); ++i) {
            if (body->m_links[i].m_rl > 0) {
                body->m_links[kept++] = body->m_links[i];
            }
        }
        body->m_links.resize(kept);
    }

    // PMX Editor never tells Bullet what shape and volume to keep: kMT does nothing there, and kVC presses
    // the body into a point.
    if (body->m_cfg.kVC > 0 || body->m_cfg.kMT > 0) {
        body->setPose(body->m_cfg.kVC > 0, body->m_cfg.kMT > 0);
    }
    // Bullet would measure the links at the first step, when the nodes may have been moved already.
    body->updateConstants();
    body->m_bUpdateRtCst = false;
    body->m_fdbvt.clear();
    if (body->m_cfg.collisions & btSoftBody::fCollision::VF_SS) {
        // btSoftBody::initializeFaceTree joins neighbours in pairs until one is left: it never ends for
        // a mesh of several pieces or without links. The faces are put in one by one, as in the Bullet of PMX Editor.
        for (int i = 0; i < body->m_faces.size(); ++i) {
            btSoftBody::Face &face = body->m_faces[i];
            face.m_leaf = body->m_fdbvt.insert(face_volume(face, 0), &face);
        }
    }
    body->updateNormals();
    body->setActivationState(DISABLE_DEACTIVATION);
    return body;
}

static const SoftBodyEntry *soft_body(const mmd_anim_bullet_world *world, int32_t index) {
    const bool found = world && index >= 0 && static_cast<size_t>(index) < world->soft_bodies.size();
    return found ? &world->soft_bodies[static_cast<size_t>(index)] : nullptr;
}

static SoftBodyEntry *soft_body(mmd_anim_bullet_world *world, int32_t index) {
    return const_cast<SoftBodyEntry *>(soft_body(const_cast<const mmd_anim_bullet_world *>(world), index));
}

static int32_t rigidbody_index_for_collision_object(
    const mmd_anim_bullet_world *world,
    const btCollisionObject *object) {
    if (!world || !object) {
        return -1;
    }
    for (size_t i = 0; i < world->rigidbodies.size(); ++i) {
        if (world->rigidbodies[i].body.get() == object) {
            return static_cast<int32_t>(i);
        }
    }
    return -1;
}

static void copy_vec3(const btVector3 &source, float target[3]) {
    target[0] = source.x();
    target[1] = source.y();
    target[2] = source.z();
}

extern "C" {

uint32_t mmd_anim_bullet_get_version(void) {
    return 1;
}

const char *mmd_anim_bullet_get_last_error(void) {
    return g_last_error.c_str();
}

mmd_anim_bullet_status mmd_anim_bullet_world_create(mmd_anim_bullet_world **out_world) {
    if (!out_world) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "out_world is null");
    }

    try {
        auto world = std::make_unique<mmd_anim_bullet_world>();
        world->collision_configuration = std::make_unique<btDefaultCollisionConfiguration>();
        world->dispatcher = std::make_unique<btCollisionDispatcher>(world->collision_configuration.get());
        world->broadphase = std::make_unique<btDbvtBroadphase>();
        world->solver = std::make_unique<btSequentialImpulseConstraintSolver>();
        world->dynamics_world = std::make_unique<btDiscreteDynamicsWorld>(
            world->dispatcher.get(),
            world->broadphase.get(),
            world->solver.get(),
            world->collision_configuration.get());
        world->dynamics_world->setGravity(btVector3(0.0f, -98.0f, 0.0f));
        // Sabi: off by default in Bullet 2.75.
        world->dynamics_world->getSolverInfo().m_splitImpulse = false;
        // Sabi: in Bullet 2.75 a body bounces however slowly it comes.
        world->dynamics_world->getSolverInfo().m_restitutionVelocityThreshold = 0.0f;
        *out_world = world.release();
        g_last_error.clear();
        return MMD_ANIM_BULLET_OK;
    } catch (const std::exception &err) {
        return fail(MMD_ANIM_BULLET_INTERNAL_ERROR, err.what());
    }
}

void mmd_anim_bullet_world_destroy(mmd_anim_bullet_world *world) {
    if (!world) {
        return;
    }
    if (world->dynamics_world) {
        for (auto &entry : world->soft_bodies) {
            take_out(*world, entry);
        }
        for (auto it = world->constraints.rbegin(); it != world->constraints.rend(); ++it) {
            world->dynamics_world->removeConstraint(it->get());
        }
        for (auto it = world->rigidbodies.rbegin(); it != world->rigidbodies.rend(); ++it) {
            world->dynamics_world->removeRigidBody(it->body.get());
        }
    }
    delete world;
}

mmd_anim_bullet_status mmd_anim_bullet_world_reset(mmd_anim_bullet_world *world) {
    if (!world) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world is null");
    }

    for (auto &entry : world->rigidbodies) {
        entry.body->setWorldTransform(entry.initial_transform);
        entry.body->setInterpolationWorldTransform(entry.initial_transform);
        entry.body->setLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
        entry.body->setAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        entry.body->setInterpolationLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
        entry.body->setInterpolationAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        entry.body->clearForces();
        entry.body->activate(true);
        if (entry.motion_state) {
            entry.motion_state->setWorldTransform(entry.initial_transform);
        }
    }
    for (auto &constraint : world->constraints) {
        constraint->setEnabled(true);
    }
    for (auto &entry : world->soft_bodies) {
        for (int i = 0; i < entry.body->m_nodes.size(); ++i) {
            btSoftBody::Node &node = entry.body->m_nodes[i];
            node.m_x = entry.body->m_X[i];
            node.m_v.setZero();
        }
        nodes_were_set(*world, entry);
    }
    world->dynamics_world->getBroadphase()->getOverlappingPairCache()->cleanProxyFromPairs(nullptr, world->dynamics_world->getDispatcher());
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_settle_to_current(mmd_anim_bullet_world *world) {
    if (!world) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world is null");
    }

    world->dynamics_world->clearForces();
    btOverlappingPairCache *pair_cache = world->dynamics_world->getPairCache();
    btDispatcher *dispatcher = world->dynamics_world->getDispatcher();

    for (auto &entry : world->rigidbodies) {
        btRigidBody *body = entry.body.get();
        body->setInterpolationWorldTransform(body->getWorldTransform());
        body->setLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
        body->setAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        body->setInterpolationLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
        body->setInterpolationAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        body->clearForces();
        body->activate(true);

        if (pair_cache && dispatcher && body->getBroadphaseHandle()) {
            pair_cache->cleanProxyFromPairs(body->getBroadphaseHandle(), dispatcher);
        }
    }

    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

// Sabi: Bullet 2.75 inside MikuMikuDance and PMX Editor damps a body after the gravity of the step is added to its
// speed, the newer one before that. A body that weighs less by its own damping moves exactly as the old one.
static void weigh(mmd_anim_bullet_world &world, btScalar substep) {
    const btVector3 gravity = world.dynamics_world->getGravity();
    for (auto &entry : world.rigidbodies) {
        if (entry.body->getInvMass() > 0) {
            entry.body->setGravity(gravity * btPow(btScalar(1) - entry.body->getLinearDamping(), substep));
        }
    }
}

mmd_anim_bullet_status mmd_anim_bullet_world_step(
    mmd_anim_bullet_world *world,
    float delta_time,
    int32_t max_sub_steps,
    float fixed_substep_seconds) {
    if (!world) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world is null");
    }
    if (!std::isfinite(delta_time) || delta_time < 0.0f || max_sub_steps < 0 ||
        !std::isfinite(fixed_substep_seconds) || fixed_substep_seconds <= 0.0f) {
        return fail(
            MMD_ANIM_BULLET_INVALID_ARGUMENT,
            "delta_time and max_sub_steps must be non-negative and fixed_substep_seconds must be positive");
    }

    weigh(*world, max_sub_steps > 0 ? fixed_substep_seconds : delta_time);
    if (world->soft_world) {
        step_soft(*world, delta_time, max_sub_steps, fixed_substep_seconds);
    } else {
        world->dynamics_world->stepSimulation(delta_time, max_sub_steps, fixed_substep_seconds);
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_add_rigidbody(
    mmd_anim_bullet_world *world,
    const mmd_anim_bullet_rigidbody_desc *desc,
    int32_t *out_index) {
    if (!world || !desc || !out_index) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world, desc, or out_index is null");
    }

    try {
        std::unique_ptr<btCollisionShape> shape(make_shape(*desc));
        if (!shape) {
            return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "unknown shape type");
        }

        btTransform initial_transform = make_transform(desc->position, desc->rotation_euler);
        btVector3 inertia(0.0f, 0.0f, 0.0f);
        const btScalar mass = btMax(desc->mass, 0.0f);
        if (mass > 0.0f) {
            shape->calculateLocalInertia(mass, inertia);
        }

        auto motion_state = std::make_unique<btDefaultMotionState>(initial_transform);
        btRigidBody::btRigidBodyConstructionInfo info(mass, motion_state.get(), shape.get(), inertia);
        info.m_linearDamping = btMax(desc->linear_damping, 0.0f);
        info.m_angularDamping = btMax(desc->angular_damping, 0.0f);
        info.m_friction = btMax(desc->friction, 0.0f);
        info.m_restitution = btMax(desc->restitution, 0.0f);

        auto body = std::make_unique<btRigidBody>(info);
        if (mass == 0.0f) {
            body->setCollisionFlags(body->getCollisionFlags() | btCollisionObject::CF_KINEMATIC_OBJECT);
        }
        body->setActivationState(DISABLE_DEACTIVATION);
        // Sabi: Bullet 2.75 knows no gyroscopic force.
        body->setFlags(body->getFlags() & ~BT_ENABLE_GYROSCOPIC_FORCE_IMPLICIT_BODY);

        const int group = 1 << btMin<uint16_t>(desc->collision_group, 15);
        const int mask = static_cast<int>(desc->collision_mask);
        world->dynamics_world->addRigidBody(body.get(), group, mask);

        RigidBodyEntry entry;
        entry.shape = std::move(shape);
        entry.motion_state = std::move(motion_state);
        entry.body = std::move(body);
        entry.initial_transform = initial_transform;
        world->rigidbodies.push_back(std::move(entry));
        *out_index = static_cast<int32_t>(world->rigidbodies.size() - 1);
        g_last_error.clear();
        return MMD_ANIM_BULLET_OK;
    } catch (const std::exception &err) {
        return fail(MMD_ANIM_BULLET_INTERNAL_ERROR, err.what());
    }
}

int32_t mmd_anim_bullet_world_get_rigidbody_count(const mmd_anim_bullet_world *world) {
    if (!world) {
        g_last_error = "world is null";
        return -1;
    }
    g_last_error.clear();
    return static_cast<int32_t>(world->rigidbodies.size());
}

mmd_anim_bullet_status mmd_anim_bullet_world_get_rigidbody_transform(
    const mmd_anim_bullet_world *world,
    int32_t index,
    float out_position[3],
    float out_rotation_xyzw[4]) {
    if (!world || !out_position || !out_rotation_xyzw) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or output buffer is null");
    }
    if (index < 0 || static_cast<size_t>(index) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "rigidbody index out of range");
    }

    const auto &entry = world->rigidbodies[static_cast<size_t>(index)];
    // Runtime bone writeback needs the completed solver pose. MotionState is
    // graphics interpolation and can lag one fixed substep behind this pose.
    const btTransform transform = entry.body->getWorldTransform();
    const btVector3 origin = transform.getOrigin();
    const btQuaternion rotation = transform.getRotation();
    out_position[0] = origin.x();
    out_position[1] = origin.y();
    out_position[2] = origin.z();
    out_rotation_xyzw[0] = rotation.x();
    out_rotation_xyzw[1] = rotation.y();
    out_rotation_xyzw[2] = rotation.z();
    out_rotation_xyzw[3] = rotation.w();
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_set_rigidbody_transform(
    mmd_anim_bullet_world *world,
    int32_t index,
    const float position[3],
    const float rotation_xyzw[4]) {
    if (!world || !position || !rotation_xyzw) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or input buffer is null");
    }
    if (index < 0 || static_cast<size_t>(index) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "rigidbody index out of range");
    }

    btTransform transform;
    transform.setIdentity();
    transform.setOrigin(btVector3(position[0], position[1], position[2]));
    transform.setRotation(btQuaternion(rotation_xyzw[0], rotation_xyzw[1], rotation_xyzw[2], rotation_xyzw[3]));

    auto &entry = world->rigidbodies[static_cast<size_t>(index)];
    entry.body->setWorldTransform(transform);
    if (entry.motion_state) {
        entry.motion_state->setWorldTransform(transform);
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

// Sabi: how joints with six freedoms hold in Bullet 2.75, the one inside MikuMikuDance and PMX Editor: both bodies are
// anchored at the joint itself, and a step takes back half of what went beyond a limit, not a fifth.
static void hold_as_old(btGeneric6DofConstraint &joint) {
    joint.setUseFrameOffset(false);
    for (int axis = 0; axis < 6; ++axis) {
        joint.setParam(BT_CONSTRAINT_STOP_ERP, btScalar(0.5), axis);
    }
}

mmd_anim_bullet_status mmd_anim_bullet_world_add_6dof_spring_joint(
    mmd_anim_bullet_world *world,
    const mmd_anim_bullet_6dof_spring_joint_desc *desc,
    int32_t *out_index) {
    if (!world || !desc || !out_index) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world, desc, or out_index is null");
    }
    if (desc->rigidbody_index_a < 0 || desc->rigidbody_index_b < 0 ||
        static_cast<size_t>(desc->rigidbody_index_a) >= world->rigidbodies.size() ||
        static_cast<size_t>(desc->rigidbody_index_b) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "joint rigidbody index out of range");
    }

    try {
        auto &body_a = *world->rigidbodies[static_cast<size_t>(desc->rigidbody_index_a)].body;
        auto &body_b = *world->rigidbodies[static_cast<size_t>(desc->rigidbody_index_b)].body;
        btTransform joint_transform = make_transform(desc->position, desc->rotation_euler);
        btTransform frame_a = body_a.getWorldTransform().inverse() * joint_transform;
        btTransform frame_b = body_b.getWorldTransform().inverse() * joint_transform;

        auto constraint = std::make_unique<btGeneric6DofSpringConstraint>(body_a, body_b, frame_a, frame_b, true);
        set_vec3_limit(*constraint, desc->translation_lower_limit, desc->translation_upper_limit);
        set_angular_limit(*constraint, desc->rotation_lower_limit, desc->rotation_upper_limit);
        for (int axis = 0; axis < 3; ++axis) {
            configure_spring_axis(*constraint, axis, desc->spring_translation_factor[axis]);
            configure_spring_axis(*constraint, axis + 3, desc->spring_rotation_factor[axis]);
        }
        hold_as_old(*constraint);
        constraint->setEquilibriumPoint();

        world->dynamics_world->addConstraint(constraint.get(), true);
        world->constraints.push_back(std::move(constraint));
        *out_index = static_cast<int32_t>(world->constraints.size() - 1);
        g_last_error.clear();
        return MMD_ANIM_BULLET_OK;
    } catch (const std::exception &err) {
        return fail(MMD_ANIM_BULLET_INTERNAL_ERROR, err.what());
    }
}

// Sabi: joints of every kind of PMX 2.1, as PMX Editor builds them: the fields of a joint mean other things
// for each kind, and a motor is on when its number is at least one.
static std::unique_ptr<btTypedConstraint> make_editor_joint(
    int32_t kind,
    const mmd_anim_bullet_6dof_spring_joint_desc &desc,
    btRigidBody &body_a,
    btRigidBody &body_b) {
    const btTransform place = make_transform(desc.position, desc.rotation_euler);
    const btTransform frame_a = body_a.getWorldTransform().inverse() * place;
    const btTransform frame_b = body_b.getWorldTransform().inverse() * place;
    const float *low = desc.translation_lower_limit;
    const float *high = desc.translation_upper_limit;
    const float *angle_low = desc.rotation_lower_limit;
    const float *angle_high = desc.rotation_upper_limit;
    const float *move = desc.spring_translation_factor;
    const float *turn = desc.spring_rotation_factor;

    switch (kind) {
    case 1: {
        auto joint = std::make_unique<btGeneric6DofConstraint>(body_a, body_b, frame_a, frame_b, true);
        joint->setLinearLowerLimit(btVector3(low[0], low[1], low[2]));
        joint->setLinearUpperLimit(btVector3(high[0], high[1], high[2]));
        joint->setAngularLowerLimit(btVector3(angle_low[0], angle_low[1], angle_low[2]));
        joint->setAngularUpperLimit(btVector3(angle_high[0], angle_high[1], angle_high[2]));
        hold_as_old(*joint);
        return joint;
    }
    case 2:
        return std::make_unique<btPoint2PointConstraint>(body_a, body_b, frame_a.getOrigin(), frame_b.getOrigin());
    case 3: {
        auto joint = std::make_unique<btConeTwistConstraint>(body_a, body_b, frame_a, frame_b);
        joint->setLimit(angle_low[2], angle_low[1], angle_low[0], move[0], move[1], move[2]);
        joint->setDamping(low[0]);
        joint->setFixThresh(high[0]);
        joint->enableMotor(low[2] >= 1.0f);
        if (low[2] >= 1.0f) {
            joint->setMaxMotorImpulse(high[2]);
            btQuaternion target;
            target.setEulerZYX(turn[2], turn[1], turn[0]);
            joint->setMotorTarget(target);
        }
        return joint;
    }
    case 4: {
        // The force of these motors is multiplied by the steps in a second in Bullet 2.75 and divided by them in ours.
        const btScalar per_second = 60 * 60;
        auto joint = std::make_unique<btSliderConstraint>(body_a, body_b, frame_a, frame_b, true);
        joint->setLowerLinLimit(low[0]);
        joint->setUpperLinLimit(high[0]);
        joint->setLowerAngLimit(angle_low[0]);
        joint->setUpperAngLimit(angle_high[0]);
        joint->setPoweredLinMotor(move[0] >= 1.0f);
        if (move[0] >= 1.0f) {
            joint->setTargetLinMotorVelocity(move[1]);
            joint->setMaxLinMotorForce(move[2] * per_second);
        }
        joint->setPoweredAngMotor(turn[0] >= 1.0f);
        if (turn[0] >= 1.0f) {
            joint->setTargetAngMotorVelocity(turn[1]);
            joint->setMaxAngMotorForce(turn[2] * per_second);
        }
        joint->setUseFrameOffset(false);
        return joint;
    }
    case 5: {
        auto joint = std::make_unique<btHingeConstraint>(body_a, body_b, frame_a, frame_b, true);
        joint->setLimit(angle_low[0], angle_high[0], move[0], move[1], move[2]);
        if (turn[0] >= 1.0f) {
            joint->enableAngularMotor(true, turn[1], turn[2]);
        }
        joint->setUseFrameOffset(false);
        return joint;
    }
    default: {
        auto joint = std::make_unique<btGeneric6DofSpringConstraint>(body_a, body_b, frame_a, frame_b, true);
        set_vec3_limit(*joint, low, high);
        set_angular_limit(*joint, angle_low, angle_high);
        for (int axis = 0; axis < 3; ++axis) {
            if (move[axis] != 0.0f) {
                joint->enableSpring(axis, true);
                // PMX Editor gives the stiffness along Z to the axis Y: a slip of its own, not repeated here.
                joint->setStiffness(axis, move[axis]);
            }
            joint->enableSpring(axis + 3, true);
            joint->setStiffness(axis + 3, turn[axis]);
        }
        hold_as_old(*joint);
        joint->setEquilibriumPoint();
        return joint;
    }
    }
}

mmd_anim_bullet_status mmd_anim_bullet_world_add_editor_joint(
    mmd_anim_bullet_world *world,
    int32_t kind,
    const mmd_anim_bullet_6dof_spring_joint_desc *desc,
    int32_t *out_index) {
    if (!world || !desc || !out_index) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world, desc, or out_index is null");
    }
    if (desc->rigidbody_index_a < 0 || desc->rigidbody_index_b < 0 ||
        static_cast<size_t>(desc->rigidbody_index_a) >= world->rigidbodies.size() ||
        static_cast<size_t>(desc->rigidbody_index_b) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "joint rigidbody index out of range");
    }

    try {
        auto &body_a = *world->rigidbodies[static_cast<size_t>(desc->rigidbody_index_a)].body;
        auto &body_b = *world->rigidbodies[static_cast<size_t>(desc->rigidbody_index_b)].body;
        auto constraint = make_editor_joint(kind, *desc, body_a, body_b);
        // The editor lets the joined bodies collide with each other.
        world->dynamics_world->addConstraint(constraint.get(), false);
        world->constraints.push_back(std::move(constraint));
        *out_index = static_cast<int32_t>(world->constraints.size() - 1);
        g_last_error.clear();
        return MMD_ANIM_BULLET_OK;
    } catch (const std::exception &err) {
        return fail(MMD_ANIM_BULLET_INTERNAL_ERROR, err.what());
    }
}

int32_t mmd_anim_bullet_world_get_constraint_count(const mmd_anim_bullet_world *world) {
    if (!world) {
        g_last_error = "world is null";
        return -1;
    }
    g_last_error.clear();
    return static_cast<int32_t>(world->constraints.size());
}

mmd_anim_bullet_status mmd_anim_bullet_world_collect_contacts(
    const mmd_anim_bullet_world *world,
    mmd_anim_bullet_contact_point *out_contacts,
    int32_t capacity,
    int32_t *out_count) {
    if (!world || !out_count) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or out_count is null");
    }
    if (capacity < 0) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "capacity must be non-negative");
    }
    if (capacity > 0 && !out_contacts) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "out_contacts is null with non-zero capacity");
    }

    int32_t count = 0;
    btDispatcher *dispatcher = world->dynamics_world->getDispatcher();
    const int manifold_count = dispatcher->getNumManifolds();
    for (int manifold_index = 0; manifold_index < manifold_count; ++manifold_index) {
        btPersistentManifold *manifold = dispatcher->getManifoldByIndexInternal(manifold_index);
        if (!manifold) {
            continue;
        }
        const int contact_count = manifold->getNumContacts();
        if (contact_count == 0) {
            continue;
        }
        const int32_t body_a = rigidbody_index_for_collision_object(
            world,
            static_cast<const btCollisionObject *>(manifold->getBody0()));
        const int32_t body_b = rigidbody_index_for_collision_object(
            world,
            static_cast<const btCollisionObject *>(manifold->getBody1()));
        if (body_a < 0 || body_b < 0) {
            continue;
        }
        for (int contact_index = 0; contact_index < contact_count; ++contact_index) {
            const btManifoldPoint &point = manifold->getContactPoint(contact_index);
            if (count < capacity) {
                auto &out = out_contacts[count];
                out.rigidbody_index_a = body_a;
                out.rigidbody_index_b = body_b;
                out.distance = point.getDistance();
                copy_vec3(point.getPositionWorldOnA(), out.position_world_on_a);
                copy_vec3(point.getPositionWorldOnB(), out.position_world_on_b);
                copy_vec3(point.m_normalWorldOnB, out.normal_world_on_b);
            }
            ++count;
        }
    }

    *out_count = count;
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_get_gravity(
    const mmd_anim_bullet_world *world,
    float out_gravity_xyz[3]) {
    if (!world || !out_gravity_xyz) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or out_gravity_xyz is null");
    }
    btVector3 gravity = world->dynamics_world->getGravity();
    out_gravity_xyz[0] = gravity.x();
    out_gravity_xyz[1] = gravity.y();
    out_gravity_xyz[2] = gravity.z();
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_set_gravity(
    mmd_anim_bullet_world *world,
    const float gravity_xyz[3]) {
    if (!world || !gravity_xyz) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or gravity_xyz is null");
    }
    if (!std::isfinite(gravity_xyz[0]) || !std::isfinite(gravity_xyz[1]) || !std::isfinite(gravity_xyz[2])) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "gravity_xyz must be finite");
    }
    world->dynamics_world->setGravity(btVector3(gravity_xyz[0], gravity_xyz[1], gravity_xyz[2]));
    if (world->soft_world) {
        world->soft_world->getWorldInfo().m_gravity = world->dynamics_world->getGravity();
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

// Sabi: impulse morphs of PMX 2.1.
mmd_anim_bullet_status mmd_anim_bullet_world_push_rigidbody(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t local,
    const float impulse[3],
    const float torque[3]) {
    if (!world || !impulse || !torque) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or input buffer is null");
    }
    if (index < 0 || static_cast<size_t>(index) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "rigidbody index out of range");
    }
    btRigidBody &body = *world->rigidbodies[static_cast<size_t>(index)].body;
    btVector3 push(impulse[0], impulse[1], impulse[2]);
    btVector3 turn(torque[0], torque[1], torque[2]);
    if (local) {
        push = body.getWorldTransform().getBasis() * push;
        turn = body.getWorldTransform().getBasis() * turn;
    }
    body.applyCentralImpulse(push);
    body.applyTorqueImpulse(turn);
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_stop_rigidbody(
    mmd_anim_bullet_world *world,
    int32_t index) {
    if (!world) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world is null");
    }
    if (index < 0 || static_cast<size_t>(index) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "rigidbody index out of range");
    }
    btRigidBody &body = *world->rigidbodies[static_cast<size_t>(index)].body;
    const btVector3 zero(0.0f, 0.0f, 0.0f);
    body.setLinearVelocity(zero);
    body.setAngularVelocity(zero);
    body.setInterpolationLinearVelocity(zero);
    body.setInterpolationAngularVelocity(zero);
    body.setInterpolationWorldTransform(body.getWorldTransform());
    body.clearForces();
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_get_rigidbody_velocity(
    const mmd_anim_bullet_world *world,
    int32_t index,
    float out_linear[3],
    float out_angular[3]) {
    if (!world || !out_linear || !out_angular) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or output buffer is null");
    }
    if (index < 0 || static_cast<size_t>(index) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "rigidbody index out of range");
    }
    const btRigidBody &body = *world->rigidbodies[static_cast<size_t>(index)].body;
    for (int i = 0; i < 3; ++i) {
        out_linear[i] = body.getLinearVelocity()[i];
        out_angular[i] = body.getAngularVelocity()[i];
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_set_rigidbody_velocity(
    mmd_anim_bullet_world *world,
    int32_t index,
    const float linear[3],
    const float angular[3]) {
    if (!world || !linear || !angular) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world or input buffer is null");
    }
    if (index < 0 || static_cast<size_t>(index) >= world->rigidbodies.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "rigidbody index out of range");
    }
    for (int i = 0; i < 3; ++i) {
        if (!std::isfinite(linear[i]) || !std::isfinite(angular[i])) {
            return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "velocity must be finite");
        }
    }
    btRigidBody &body = *world->rigidbodies[static_cast<size_t>(index)].body;
    const btVector3 move(linear[0], linear[1], linear[2]);
    const btVector3 turn(angular[0], angular[1], angular[2]);
    body.setLinearVelocity(move);
    body.setAngularVelocity(turn);
    body.setInterpolationLinearVelocity(move);
    body.setInterpolationAngularVelocity(turn);
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_create_soft(mmd_anim_bullet_world **out_world) {
    if (!out_world) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "out_world is null");
    }

    try {
        auto world = std::make_unique<mmd_anim_bullet_world>();
        world->collision_configuration = std::make_unique<btSoftBodyRigidBodyCollisionConfiguration>();
        world->dispatcher = std::make_unique<btCollisionDispatcher>(world->collision_configuration.get());
        world->broadphase = std::make_unique<btDbvtBroadphase>();
        world->solver = std::make_unique<btSequentialImpulseConstraintSolver>();
        auto soft_world = std::make_unique<SoftWorld>(
            world->dispatcher.get(),
            world->broadphase.get(),
            world->solver.get(),
            world->collision_configuration.get());
        world->soft_world = soft_world.get();
        world->dynamics_world = std::move(soft_world);
        world->dynamics_world->setGravity(btVector3(0.0f, -98.0f, 0.0f));
        world->soft_world->getWorldInfo().m_gravity = world->dynamics_world->getGravity();
        world->dynamics_world->getSolverInfo().m_splitImpulse = false;
        // Sabi: in Bullet 2.75 a body bounces however slowly it comes.
        world->dynamics_world->getSolverInfo().m_restitutionVelocityThreshold = 0.0f;
        *out_world = world.release();
        g_last_error.clear();
        return MMD_ANIM_BULLET_OK;
    } catch (const std::exception &err) {
        return fail(MMD_ANIM_BULLET_INTERNAL_ERROR, err.what());
    }
}

mmd_anim_bullet_status mmd_anim_bullet_world_add_soft_body(
    mmd_anim_bullet_world *world,
    const mmd_anim_bullet_soft_body_desc *desc,
    int32_t *out_index) {
    if (!world || !desc || !out_index) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "world, desc, or out_index is null");
    }
    if (!world->soft_world) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "the world was not made for soft bodies");
    }
    if (desc->node_count < 1 || desc->index_count < 0 || desc->pin_count < 0 || desc->anchor_count < 0 ||
        (!desc->rope && desc->index_count < 3)) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "a soft body needs nodes and faces");
    }
    if (!desc->positions || (desc->index_count > 0 && !desc->indices) || (desc->pin_count > 0 && !desc->pins) ||
        (desc->anchor_count > 0 && !desc->anchors)) {
        return fail(MMD_ANIM_BULLET_NULL_POINTER, "an array of the soft body is null");
    }
    for (int32_t i = 0; i < desc->node_count; ++i) {
        const float *place = desc->positions + size_t(i) * 3;
        if (!sane(btVector3(place[0], place[1], place[2]), btScalar(1.0e6))) {
            return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "a node of the soft body is out of bounds");
        }
    }
    for (int32_t i = 0; i < desc->index_count; ++i) {
        if (desc->indices[i] < 0 || desc->indices[i] >= desc->node_count) {
            return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body index out of range");
        }
    }

    try {
        SoftBodyEntry entry;
        entry.body = make_soft_body(*world, *desc);
        entry.group = 1 << btMin<uint16_t>(desc->settings.collision_group, 15);
        entry.mask = static_cast<int>(desc->settings.collision_mask);
        entry.collisions = entry.body->m_cfg.collisions;
        entry.pressure = entry.body->m_cfg.kPR;
        world->soft_bodies.push_back(std::move(entry));
        put_in(*world, world->soft_bodies.back());
        *out_index = static_cast<int32_t>(world->soft_bodies.size() - 1);
        g_last_error.clear();
        return MMD_ANIM_BULLET_OK;
    } catch (const std::exception &err) {
        return fail(MMD_ANIM_BULLET_INTERNAL_ERROR, err.what());
    }
}

mmd_anim_bullet_status mmd_anim_bullet_world_get_soft_body_counts(
    const mmd_anim_bullet_world *world,
    int32_t index,
    mmd_anim_bullet_soft_body_counts *out_counts) {
    const SoftBodyEntry *entry = soft_body(world, index);
    if (!entry || !out_counts) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body index out of range or out_counts is null");
    }
    const btSoftBody &body = *entry->body;
    *out_counts = {};
    out_counts->nodes = body.m_nodes.size();
    out_counts->links = body.m_links.size();
    out_counts->faces = body.m_faces.size();
    out_counts->clusters = body.m_clusters.size();
    out_counts->anchors = body.m_anchors.size();
    out_counts->broken = entry->in_world ? 0 : 1;
    for (int i = 0; i < body.m_links.size(); ++i) {
        out_counts->bending_links += body.m_links[i].m_bbending ? 1 : 0;
    }
    for (int i = 0; i < body.m_nodes.size(); ++i) {
        out_counts->pins += body.m_nodes[i].m_im > 0 ? 0 : 1;
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_get_soft_body_settings(
    const mmd_anim_bullet_world *world,
    int32_t index,
    mmd_anim_bullet_soft_body_settings *out_settings) {
    const SoftBodyEntry *entry = soft_body(world, index);
    if (!entry || !out_settings) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body index out of range or out_settings is null");
    }
    const btSoftBody &body = *entry->body;
    const btSoftBody::Config &cfg = body.m_cfg;
    *out_settings = {};
    for (int group = 0; group < 16; ++group) {
        out_settings->collision_group = entry->group == 1 << group ? static_cast<uint16_t>(group) : out_settings->collision_group;
    }
    out_settings->collision_mask = static_cast<uint16_t>(entry->mask);
    out_settings->cluster_count = body.m_clusters.size();
    out_settings->flags = body.m_clusters.size() > 0 ? MMD_ANIM_BULLET_SOFT_CLUSTERS : 0;
    for (int i = 0; i < body.m_links.size(); ++i) {
        out_settings->flags |= body.m_links[i].m_bbending ? MMD_ANIM_BULLET_SOFT_BENDING_LINKS : 0;
    }
    out_settings->total_mass = body.getTotalMass();
    out_settings->margin = body.getCollisionShape()->getMargin();
    switch (cfg.aeromodel) {
    case btSoftBody::eAeroModel::V_TwoSided: out_settings->aero_model = 1; break;
    case btSoftBody::eAeroModel::V_OneSided: out_settings->aero_model = 2; break;
    case btSoftBody::eAeroModel::F_TwoSided: out_settings->aero_model = 3; break;
    case btSoftBody::eAeroModel::F_OneSided: out_settings->aero_model = 4; break;
    default: out_settings->aero_model = 0;
    }
    const float config[] = {cfg.kVCF, cfg.kDP, cfg.kDG, cfg.kLF, entry->pressure, cfg.kVC, cfg.kDF, cfg.kMT, cfg.kCHR,
                            cfg.kKHR, cfg.kSHR, cfg.kAHR, cfg.kSRHR_CL, cfg.kSKHR_CL, cfg.kSSHR_CL, cfg.kSR_SPLT_CL,
                            cfg.kSK_SPLT_CL, cfg.kSS_SPLT_CL};
    std::copy(std::begin(config), std::end(config), out_settings->config);
    const int iterations[] = {cfg.viterations, cfg.piterations, cfg.diterations, cfg.citerations};
    std::copy(std::begin(iterations), std::end(iterations), out_settings->iterations);
    const btSoftBody::Material &material = *body.m_materials[body.m_materials.size() - 1];
    out_settings->stiffness[0] = material.m_kLST;
    out_settings->stiffness[1] = material.m_kAST;
    out_settings->stiffness[2] = material.m_kVST;
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_get_soft_body_nodes(
    const mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node_count,
    float *out_positions,
    float *out_normals,
    float *out_velocities) {
    const SoftBodyEntry *entry = soft_body(world, index);
    if (!entry || node_count != entry->body->m_nodes.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body index or node_count is wrong");
    }
    for (int i = 0; i < node_count; ++i) {
        const btSoftBody::Node &node = entry->body->m_nodes[i];
        if (out_positions) {
            copy_vec3(node.m_x, out_positions + size_t(i) * 3);
        }
        if (out_normals) {
            copy_vec3(node.m_n, out_normals + size_t(i) * 3);
        }
        if (out_velocities) {
            copy_vec3(node.m_v, out_velocities + size_t(i) * 3);
        }
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_set_soft_body_nodes(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node_count,
    const float *positions,
    const float *velocities) {
    SoftBodyEntry *entry = soft_body(world, index);
    if (!entry || !positions || node_count != entry->body->m_nodes.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body index, node_count or positions are wrong");
    }
    const auto read = [](const float *from, int i) { return btVector3(from[i * 3], from[i * 3 + 1], from[i * 3 + 2]); };
    for (int i = 0; i < node_count; ++i) {
        if (!sane(read(positions, i), FARTHEST) || (velocities && !sane(read(velocities, i), btScalar(1.0e9)))) {
            return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "a node of the soft body is out of bounds");
        }
    }
    for (int i = 0; i < node_count; ++i) {
        btSoftBody::Node &node = entry->body->m_nodes[i];
        node.m_x = read(positions, i);
        node.m_v = velocities && node.m_im > 0 ? read(velocities, i) : btVector3(0, 0, 0);
    }
    nodes_were_set(*world, *entry);
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_move_soft_body_node(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node,
    const float position[3]) {
    SoftBodyEntry *entry = soft_body(world, index);
    if (!entry || !position || node < 0 || node >= entry->body->m_nodes.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body or node index out of range");
    }
    const btVector3 place(position[0], position[1], position[2]);
    if (!sane(place, FARTHEST)) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "a node of the soft body is out of bounds");
    }
    entry->body->m_nodes[node].m_x = place;
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

mmd_anim_bullet_status mmd_anim_bullet_world_push_soft_body_node(
    mmd_anim_bullet_world *world,
    int32_t index,
    int32_t node,
    const float velocity[3]) {
    SoftBodyEntry *entry = soft_body(world, index);
    if (!entry || !velocity || node < 0 || node >= entry->body->m_nodes.size()) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "soft body or node index out of range");
    }
    const btVector3 push(velocity[0], velocity[1], velocity[2]);
    if (!sane(push, btScalar(1.0e9))) {
        return fail(MMD_ANIM_BULLET_INVALID_ARGUMENT, "velocity is out of bounds");
    }
    // A pinned node stays where it is put.
    if (entry->body->m_nodes[node].m_im > 0) {
        entry->body->m_nodes[node].m_v += push;
    }
    g_last_error.clear();
    return MMD_ANIM_BULLET_OK;
}

}
