// Tells openclip when a level is completed, or gets a new best. What happens with that is decided in
// openclip, in crates/core/src/geometry_dash.rs.

#include <Geode/Geode.hpp>
#include <Geode/modify/PlayLayer.hpp>

#include "reporter.hpp"

using namespace geode::prelude;

static Reporter& reporter() {
    // Not through `string()`, which Windows would take for its own old alphabet.
    // Never taken down. The game would have to wait for it while closing.
    static auto* reporter = new Reporter(
        std::filesystem::path(Mod::get()->getConfigDir(true).native()) / "address.txt"
    );
    return *reporter;
}

$on_mod(Loaded) {
    reporter();
}

class $modify(PlayLayer) {
    // Practice, and starting in the middle, don't count in the game either.
    bool counts() {
        return m_level && !m_isPracticeMode && !m_isTestMode;
    }

    void levelComplete() {
        // Before the game's own, which may leave the level.
        if (this->counts()) reporter().report("complete", m_level->m_levelName, 100);
        PlayLayer::levelComplete();
    }

    void showNewBest(bool newReward, int orbs, int diamonds, bool demonKey, bool noRetry, bool noTitle) {
        if (this->counts() && !m_isPlatformer) {
            reporter().report("best", m_level->m_levelName, this->getCurrentPercentInt());
        }
        PlayLayer::showNewBest(newReward, orbs, diamonds, demonKey, noRetry, noTitle);
    }
};
