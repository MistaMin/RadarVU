// Offscreen UI audit for RadarVU: feeds the processor a stepped stereo programme, renders the editor
// to PNG in both display modes, and runs an offscreen visual sweep that proves every parameter moves
// the GUI. Each render is preceded by a reset + full re-feed so the radar history and sweep are
// identical except for the one parameter under test. Mirrors ArcVu's qa/UiAudit.cpp. No window opens.
#include <JuceHeader.h>
#include "PluginProcessor.h"
#include <cmath>
#include <iostream>
#include <memory>
#include <atomic>
#include <thread>
#include <tuple>
#include <vector>
#include "MusicAudit.h"

static int countChanged(const juce::Image& a, const juce::Image& b) {
    const int w = juce::jmin(a.getWidth(), b.getWidth());
    const int h = juce::jmin(a.getHeight(), b.getHeight());
    int n = 0;
    for (int y = 0; y < h; ++y) {
        for (int x = 0; x < w; ++x) {
            auto ca = a.getPixelAt(x, y);
            auto cb = b.getPixelAt(x, y);
            if (std::abs(ca.getRed() - cb.getRed()) > 24 || std::abs(ca.getGreen() - cb.getGreen()) > 24 ||
                std::abs(ca.getBlue() - cb.getBlue()) > 24)
                ++n;
        }
    }
    return n;
}

// A mono bus is one channel (BS.1770): the same programme must read 3 dB below the identical signal on
// both stereo channels, and every sample of each block must be metered. The programme is silent in the
// first half of every block, so a meter that reads only part of a block shows silence. Audio stays unchanged.
static bool monoBus() {
    auto run = [](int channels) {
        RadarVuProcessor proc;
        juce::AudioProcessor::BusesLayout layout;
        const auto set = channels == 1 ? juce::AudioChannelSet::mono() : juce::AudioChannelSet::stereo();
        layout.inputBuses.add(set);
        layout.outputBuses.add(set);
        const bool layoutOk = proc.setBusesLayout(layout);
        proc.prepareToPlay(48000.0, 512);
        juce::AudioBuffer<float> buf(channels, 512), original(channels, 512);
        juce::MidiBuffer midi;
        float maxDifference = 0.0f;
        for (int frame = 0; frame < 48000 * 2; frame += 512) {
            for (int c = 0; c < channels; ++c)
                for (int i = 0; i < 512; ++i)
                    buf.setSample(c, i, i < 256 ? 0.0f : 0.2f * std::sin(0.13f * (float) (frame + i)));
            original.makeCopyOf(buf);
            proc.processBlock(buf, midi);
            for (int c = 0; c < channels; ++c)
                for (int i = 0; i < 512; ++i)
                    maxDifference = juce::jmax(maxDifference, std::abs(buf.getSample(c, i) - original.getSample(c, i)));
        }
        RadarVuReadings r {};
        proc.readings(r);
        return std::tuple<bool, float, float>(layoutOk, r.momentary, maxDifference);
    };
    const auto [monoLayout, monoLoudness, monoDiff] = run(1);
    const auto [stereoLayout, stereoLoudness, stereoDiff] = run(2);
    const bool ok = monoLayout && stereoLayout && monoLoudness > -60.0f
        && std::abs(monoLoudness - (stereoLoudness - 3.01f)) < 0.3f && monoDiff == 0.0f && stereoDiff == 0.0f;
    std::cout << (ok ? "  PASS" : "  FAIL") << "  mono bus: " << monoLoudness << " LUFS, stereo " << stereoLoudness
              << " LUFS (want 3 dB apart), audio unchanged\n";
    return ok;
}

// A host block larger than the size given to prepareToPlay is metered in chunks on the audio thread:
// the readings must equal those of small blocks and the audio must stay untouched.
static bool largeBlock() {
    auto run = [](int block) {
        RadarVuProcessor proc;
        proc.prepareToPlay(48000.0, 256);
        juce::AudioBuffer<float> buf(2, block), original(2, block);
        juce::MidiBuffer midi;
        float maxDifference = 0.0f;
        for (int frame = 0; frame + block <= 48000 * 2; frame += block) {
            for (int c = 0; c < 2; ++c)
                for (int i = 0; i < block; ++i)
                    buf.setSample(c, i, (c ? 0.15f : 0.2f) * std::sin(0.07f * (float) (frame + i)));
            original.makeCopyOf(buf);
            proc.processBlock(buf, midi);
            for (int c = 0; c < 2; ++c)
                for (int i = 0; i < block; ++i)
                    maxDifference = juce::jmax(maxDifference, std::abs(buf.getSample(c, i) - original.getSample(c, i)));
        }
        RadarVuReadings r {};
        proc.readings(r);
        return std::tuple<float, float, float>(r.momentary, r.integrated, maxDifference);
    };
    const auto [smallM, smallI, smallDiff] = run(256);
    const auto [bigM, bigI, bigDiff] = run(16000); // 16000 divides two seconds, and exceeds the 4096-frame reserve
    const bool ok = smallM > -60.0f && std::abs(smallM - bigM) < 0.01f && std::abs(smallI - bigI) < 0.01f
        && smallDiff == 0.0f && bigDiff == 0.0f;
    std::cout << (ok ? "  PASS" : "  FAIL") << "  16000-frame blocks read " << bigM << " / " << bigI << " LUFS, 256-frame blocks "
              << smallM << " / " << smallI << " LUFS, audio unchanged\n";
    return ok;
}

// The audio thread meters while the message thread changes settings and paints: the shared meter is locked,
// so this must finish, keep the readings finite and leave the audio untouched (a run under a thread
// sanitiser is the stronger check; this one catches a deadlock or a torn reset).
static bool threadedUse() {
    RadarVuProcessor proc;
    proc.prepareToPlay(48000.0, 256);
    std::atomic<bool> stop { false };
    std::atomic<float> maxDifference { 0.0f };
    std::thread audio([&] {
        juce::AudioBuffer<float> buf(2, 256), original(2, 256);
        juce::MidiBuffer midi;
        for (int block = 0; !stop; ++block) {
            for (int c = 0; c < 2; ++c)
                for (int i = 0; i < 256; ++i) buf.setSample(c, i, 0.2f * std::sin(0.05f * (float) (block * 256 + i)));
            original.makeCopyOf(buf);
            proc.processBlock(buf, midi);
            for (int i = 0; i < 256; ++i)
                maxDifference = juce::jmax(maxDifference.load(), std::abs(buf.getSample(0, i) - original.getSample(0, i)));
        }
    });
    std::vector<RadarVuPaint> cmds(8192);
    int painted = 0;
    for (int round = 0; round < 400; ++round) {
        proc.getParameters()[6]->setValueNotifyingHost((round % 4) / 3.0f);        // resolution: clears the trail
        proc.getParameters()[4]->setValueNotifyingHost((round % 5) / 4.0f);        // sweep window
        proc.getParameters()[0]->setValueNotifyingHost((round % 10) / 9.0f);       // meter type
        painted += proc.paint(cmds.data(), (int) cmds.size()) > 0 ? 1 : 0;
        if (round % 50 == 0) proc.resetLoudness();
        juce::Thread::sleep(2);
    }
    stop = true;
    audio.join();
    RadarVuReadings r {};
    proc.readings(r);
    const bool ok = painted == 400 && std::isfinite(r.momentary) && maxDifference.load() == 0.0f;
    std::cout << (ok ? "  PASS" : "  FAIL") << "  audio thread against settings changes and paints: " << painted << " paints\n";
    return ok;
}

// State round trip without a host: every parameter set to a non-default value, saved with
// getStateInformation, restored into a fresh processor with setStateInformation, then compared.
static bool stateRoundTrip() {
    // A fresh plug-in must start at the documented defaults, with no state restored.
    {
        RadarVuProcessor fresh;
        auto* t = dynamic_cast<juce::AudioParameterFloat*>(fresh.getParameters()[2]);
        auto* cl = dynamic_cast<juce::AudioParameterFloat*>(fresh.getParameters()[3]);
        const bool defaultsOk = t && cl && std::abs(t->get() + 14.0f) < 0.051f && std::abs(cl->get() + 1.0f) < 0.051f;
        std::cout << (defaultsOk ? "  PASS" : "  FAIL") << "  fresh defaults: target " << (t ? t->get() : 0.0f)
                  << " LUFS, ceiling " << (cl ? cl->get() : 0.0f) << " dBTP (want -14 / -1)\n";
        if (!defaultsOk) return false;
    }
    RadarVuProcessor a;
    const float values[8] = { 0.13f, 0.5f, 0.87f, 0.24f, 0.61f, 0.98f, 1.0f, 0.8f };
    int i = 0;
    for (auto* p : a.getParameters()) if (i < 8) p->setValueNotifyingHost(values[i++]);
    juce::MemoryBlock blob;
    a.getStateInformation(blob);
    RadarVuProcessor b;
    b.setStateInformation(blob.getData(), (int) blob.getSize());
    bool ok = true;
    for (int k = 0; k < 8; ++k) {
        auto* pa = a.getParameters()[k];
        auto* pb = b.getParameters()[k];
        // Compare what the user sees, which covers choice and free-value parameters alike.
        const auto ta = pa->getText(pa->getValue(), 40), tb = pb->getText(pb->getValue(), 40);
        const bool same = ta == tb;
        std::cout << "  " << (same ? "PASS" : "FAIL") << "  state " << pa->getName(40) << ": saved '"
                  << ta << "', restored '" << tb << "'\n";
        ok = ok && same;
    }
    // A project saved in the earlier <P id index> layout must still load.
    juce::XmlElement old("RadarVU");
    const char* ids[6] = { "meter", "reference", "target", "ceiling", "window", "mode" };
    const int idx[6] = { 1, 0, 2, 1, 3, 1 };
    for (int k = 0; k < 6; ++k) { auto* e = old.createNewChildElement("P"); e->setAttribute("id", ids[k]); e->setAttribute("index", idx[k]); }
    juce::MemoryBlock oldBlob;
    juce::AudioProcessor::copyXmlToBinary(old, oldBlob);
    RadarVuProcessor c;
    c.getParameters()[6]->setValueNotifyingHost(0.0f);
    c.getParameters()[7]->setValueNotifyingHost(1.0f);
    c.setStateInformation(oldBlob.getData(), (int) oldBlob.getSize());
    const bool defaultsOk = dynamic_cast<juce::AudioParameterChoice*>(c.getParameters()[6])->getIndex() == 2
        && dynamic_cast<juce::AudioParameterChoice*>(c.getParameters()[7])->getIndex() == 0;
    ok = ok && defaultsOk;
    std::cout << (defaultsOk ? "  PASS" : "  FAIL") << "  old project defaults: 720 points / Stock Dark\n";
    // Old projects stored target and ceiling as choice indices: -23/-18/-16/-14 LUFS and -1/-2/-3 dBTP.
    const juce::String oldText[6] = { {}, {}, "-16.0 LUFS", "-2.0 dBTP", {}, {} };
    for (int k = 0; k < 6; ++k) {
        auto* pc = c.getParameters()[k];
        auto* choiceParam = dynamic_cast<juce::AudioParameterChoice*>(pc);
        const bool same = choiceParam ? choiceParam->getIndex() == idx[k]
                                      : pc->getText(pc->getValue(), 40).replace(juce::String::charToString(0x2212), "-") == oldText[k];
        std::cout << "  " << (same ? "PASS" : "FAIL") << "  old layout " << ids[k] << ": restored '"
                  << pc->getText(pc->getValue(), 40) << "'\n";
        ok = ok && same;
    }
    // Free values: a custom target and ceiling survive, and the same state saved by the PARAM layout
    // of the previous release (index only, no exact value) still maps to the old fixed values.
    {
        RadarVuProcessor custom;
        custom.setTarget(-17.3f);
        custom.setCeiling(-2.7f);
        juce::MemoryBlock customBlob;
        custom.getStateInformation(customBlob);
        RadarVuProcessor restored;
        restored.setStateInformation(customBlob.getData(), (int) customBlob.getSize());
        auto* t = dynamic_cast<juce::AudioParameterFloat*>(restored.getParameters()[2]);
        auto* cl = dynamic_cast<juce::AudioParameterFloat*>(restored.getParameters()[3]);
        const bool customOk = t && cl && std::abs(t->get() + 17.3f) < 0.051f && std::abs(cl->get() + 2.7f) < 0.051f;
        std::cout << (customOk ? "  PASS" : "  FAIL") << "  custom target/ceiling restored: "
                  << (t ? t->get() : 0.0f) << " / " << (cl ? cl->get() : 0.0f) << "\n";
        ok = ok && customOk;

        // A typed value may carry a typographic minus (U+2212) instead of the ASCII one.
        const float typed = t ? t->convertFrom0to1(static_cast<juce::AudioProcessorParameter*>(t)->getValueForText(juce::String::charToString(0x2212) + "20.5 LUFS")) : 0.0f;
        const bool typedOk = std::abs(typed + 20.5f) < 0.051f;
        std::cout << (typedOk ? "  PASS" : "  FAIL") << "  typed target with a typographic minus: " << typed << "\n";
        ok = ok && typedOk;

        juce::XmlElement previous("RadarVU");
        for (auto [id, index] : { std::pair<const char*, int> { "target", 0 }, { "ceiling", 2 } }) {
            auto* e = previous.createNewChildElement("PARAM");
            e->setAttribute("id", id);
            e->setAttribute("value", index);
        }
        juce::MemoryBlock previousBlob;
        juce::AudioProcessor::copyXmlToBinary(previous, previousBlob);
        RadarVuProcessor migrated;
        migrated.setStateInformation(previousBlob.getData(), (int) previousBlob.getSize());
        auto* mt = dynamic_cast<juce::AudioParameterFloat*>(migrated.getParameters()[2]);
        auto* mc = dynamic_cast<juce::AudioParameterFloat*>(migrated.getParameters()[3]);
        const bool migratedOk = mt && mc && std::abs(mt->get() + 23.0f) < 0.051f && std::abs(mc->get() + 3.0f) < 0.051f;
        std::cout << (migratedOk ? "  PASS" : "  FAIL") << "  previous-release state migrates to -23 LUFS / -3 dBTP\n";
        ok = ok && migratedOk;

        custom.setTarget(-99.0f);
        custom.setCeiling(7.0f);
        auto* ct = dynamic_cast<juce::AudioParameterFloat*>(custom.getParameters()[2]);
        auto* cc = dynamic_cast<juce::AudioParameterFloat*>(custom.getParameters()[3]);
        const bool clampOk = ct->get() == RadarVuProcessor::targetMin && cc->get() == RadarVuProcessor::ceilingMax;
        std::cout << (clampOk ? "  PASS" : "  FAIL") << "  out-of-range values clamp to " << ct->get() << " / " << cc->get() << "\n";
        ok = ok && clampOk;
    }
    // Every new setting combination survives a fresh processor, not only a few representative values.
    for (int resolution = 0; resolution < 4; ++resolution) {
        for (int skin = 0; skin < 6; ++skin) {
            a.getParameters()[6]->setValueNotifyingHost(resolution / 3.0f);
            a.getParameters()[7]->setValueNotifyingHost(skin / 5.0f);
            a.getStateInformation(blob);
            RadarVuProcessor restored;
            restored.setStateInformation(blob.getData(), (int) blob.getSize());
            const bool same = dynamic_cast<juce::AudioParameterChoice*>(restored.getParameters()[6])->getIndex() == resolution
                && dynamic_cast<juce::AudioParameterChoice*>(restored.getParameters()[7])->getIndex() == skin;
            ok = ok && same;
            std::cout << (same ? "  PASS" : "  FAIL") << "  resolution/skin state " << resolution << "/" << skin << "\n";
        }
    }
    return ok;
}

int main(int argc, char** argv) {
    // Optional real programme test, using the same processor and editor as the plugin.
    if (argc >= 4 && juce::String(argv[2]) == "--music")
        return auditMusic(argc, argv);
    std::cout << "processing (mono bus, large blocks, threads):\n";
    const bool monoOk = monoBus() && largeBlock() && threadedUse();
    std::cout << "state round trip (no host):\n";
    const bool stateOk = stateRoundTrip() && monoOk;
    std::cout << (stateOk ? "state round trip: PASS\n" : "state round trip: FAIL\n");

    juce::File outDir = juce::File::getCurrentWorkingDirectory();
    if (argc > 1) outDir = juce::File(argv[1]);
    outDir.createDirectory();

    RadarVuProcessor proc;
    proc.prepareToPlay(48000.0, 512);

    const int sr = 48000;
    const int totalFrames = sr * 70;
    juce::AudioBuffer<float> buf(2, 512);
    juce::MidiBuffer midi;
    const double step = juce::MathConstants<double>::twoPi * 1000.0 / sr;

    auto levelAt = [](double t) -> double {
        if (t < 20) return -23.0;
        if (t < 30) return -26.0;
        if (t < 40) return -18.0;
        if (t < 50) return -30.0;
        if (t < 60) return -14.0;
        // Final window: a cosine sweep -36 .. -6 .. -36 dBFS so the radar fill spans the full heat ramp.
        const double tt = (t - 60.0) / 10.0;
        return -36.0 + 30.0 * (0.5 - 0.5 * std::cos(tt * 2.0 * juce::MathConstants<double>::pi));
    };

    double phase = 0.0;
    auto feedAll = [&]() {
        phase = 0.0;
        int frame = 0;
        while (frame < totalFrames) {
            const int n = juce::jmin(512, totalFrames - frame);
            buf.setSize(2, n, false, false, true);
            const double t0 = (double) frame / sr;
            for (int i = 0; i < n; ++i) {
                const double t = t0 + (double) i / sr;
                const float amp = (float) std::pow(10.0, levelAt(t) / 20.0);
                const float v = amp * (float) std::sin(phase);
                phase += step;
                buf.setSample(0, i, v);
                buf.setSample(1, i, v);
            }
            proc.processBlock(buf, midi);
            frame += n;
        }
    };

    std::unique_ptr<juce::AudioProcessorEditor> editor(proc.createEditor());
    editor->setSize(1100, 560);

    auto render = [&]() {
        juce::Image img(juce::Image::ARGB, 1100, 560, true);
        juce::Graphics g(img);
        editor->paintEntireComponent(g, true);
        return img;
    };

    auto save = [&](const juce::String& name, const juce::Image& img) {
        auto file = outDir.getChildFile(name);
        if (file.existsAsFile()) file.deleteFile();
        juce::FileOutputStream stream(file);
        juce::PNGImageFormat png;
        const bool ok = stream.openedOk() && png.writeImageToStream(img, stream);
        std::cout << (ok ? "wrote " : "FAILED ") << file.getFullPathName() << std::endl;
        return ok;
    };

    auto hostParams = proc.getParameters();
    auto choice = [&](int i) { return dynamic_cast<juce::AudioParameterChoice*>(hostParams[i]); };
    auto setChoice = [&](int i, int index) {
        // Target (2) and ceiling (3) are free values; the sweep uses the values the old lists offered.
        static const float targets[4] = { -23.0f, -18.0f, -16.0f, -14.0f };
        static const float ceilings[3] = { -1.0f, -2.0f, -3.0f };
        if (auto* f = dynamic_cast<juce::AudioParameterFloat*>(hostParams[i])) {
            f->setValueNotifyingHost(f->convertTo0to1(i == 2 ? targets[index] : ceilings[index]));
            return;
        }
        auto* p = choice(i);
        const int n = p->choices.size();
        p->setValueNotifyingHost(n > 1 ? (float) index / (float) (n - 1) : 0.0f);
    };
    // Order: meter(0), reference(1), target(2), ceiling(3), window(4), mode(5).
    const int defaults[8] = { 0, 1, 3, 0, 1, 0, 2, 0 };
    const int extremes[8] = { 9, 0, 0, 2, 4, 1, 3, 5 };
    const char* names[8] = { "meter", "reference", "target", "ceiling", "window", "mode", "resolution", "skin" };

    // Reset the meter, apply the given parameter state, and re-feed the whole programme so every
    // render is deterministic apart from the one parameter under test.
    auto renderState = [&](const int* vals) {
        proc.resetLoudness();
        for (int j = 0; j < 8; ++j) setChoice(j, vals[j]);
        feedAll();
        return render();
    };

    bool ok = save("radarvu-radar.png", renderState(defaults));
    int spectrumVals[8];
    for (int j = 0; j < 8; ++j) spectrumVals[j] = defaults[j];
    spectrumVals[5] = 1; // spectrum mode
    ok = save("radarvu-spectrum.png", renderState(spectrumVals)) && ok;

    juce::Image baseline = renderState(defaults);
    int failures = 0;
    std::cout << "offscreen visual sweep (baseline = defaults):" << std::endl;
    for (int i = 0; i < 8; ++i) {
        int vals[8];
        for (int j = 0; j < 8; ++j) vals[j] = defaults[j];
        vals[i] = extremes[i];
        juce::Image changed = renderState(vals);
        const int diff = countChanged(baseline, changed);
        save(juce::String("sweep-") + names[i] + ".png", changed);
        const bool shown = diff > 0;
        if (!shown) ++failures;
        std::cout << (shown ? "  PASS  " : "  FAIL  ") << names[i] << " changes " << diff
                  << " pixels (" << (100.0 * diff / (1100.0 * 560.0)) << "%)" << std::endl;
    }

    std::cout << (failures == 0 ? "visual sweep: all parameters shown in the GUI" : "visual sweep: FAILURES")
              << std::endl;

    // Fill and FFT toggles (UI-only, not host parameters).
    int toggleFailures = 0;
    auto checkToggle = [&](const char* name, const juce::Image& on, const juce::Image& off) {
        const int diff = countChanged(on, off);
        const bool shown = diff > 0;
        if (!shown) ++toggleFailures;
        std::cout << (shown ? "  PASS  " : "  FAIL  ") << name << " toggle changes " << diff << " pixels" << std::endl;
    };

    proc.setFill(true);
    juce::Image fillOn = renderState(defaults);
    proc.setFill(false);
    juce::Image fillOff = render();
    proc.setFill(true);
    save("sweep-fill-off.png", fillOff);
    checkToggle("fill", fillOn, fillOff);

    int specVals[8];
    for (int j = 0; j < 8; ++j) specVals[j] = defaults[j];
    specVals[5] = 1; // spectrum mode
    proc.setFft(true);
    juce::Image fftOn = renderState(specVals);
    proc.setFft(false);
    juce::Image fftOff = render();
    proc.setFft(true);
    save("sweep-fft-off.png", fftOff);
    checkToggle("fft", fftOn, fftOff);

    std::cout << (toggleFailures == 0 ? "toggles: fill and fft switch the GUI" : "toggles: FAILURES") << std::endl;
    // Every skin in both modes at the smallest, normal and largest supported size. Feed once
    // per skin; resizing must neither reset the history nor change a detector reading.
    for (int skin = 0; skin < 6; ++skin) {
        int values[8] = { 9, 1, 3, 0, 1, 0, 2, skin };
        renderState(values);
        for (int mode = 0; mode < 2; ++mode) {
            setChoice(5, mode);
            for (int width : { 440, 1100, 4000 }) {
                const int height = juce::roundToInt(width * 560.0 / 1100.0);
                editor->setSize(width, height);
                juce::Image image(juce::Image::ARGB, width, height, true);
                { juce::Graphics g(image); editor->paintEntireComponent(g, true); }
                ok = save("skin-" + juce::String(skin) + "-" + (mode == 0 ? "radar" : "spectrum")
                    + "-" + juce::String(width) + ".png", image) && ok;
            }
        }
    }
    editor->setSize(1100, 560);
    // Contact sheets are rendered by the audit itself, retaining links to each full-size PNG.
    for (const auto& mode : { "radar", "spectrum" }) {
        for (int width : { 440, 1100, 4000 }) {
            const int thumbWidth = width == 440 ? 440 : 660;
            const int thumbHeight = juce::roundToInt(thumbWidth * 560.0 / 1100.0);
            juce::Image overview(juce::Image::ARGB, thumbWidth * 3, thumbHeight * 2, true);
            juce::Graphics g(overview);
            for (int skin = 0; skin < 6; ++skin) {
                auto source = juce::ImageFileFormat::loadFrom(outDir.getChildFile("skin-" + juce::String(skin)
                    + "-" + mode + "-" + juce::String(width) + ".png"));
                if (!source.isValid()) { ok = false; continue; }
                g.drawImage(source, juce::Rectangle<float>((float) ((skin % 3) * thumbWidth),
                    (float) ((skin / 3) * thumbHeight), (float) thumbWidth, (float) thumbHeight));
            }
            ok = save("skins-" + juce::String(mode) + "-" + juce::String(width) + ".png", overview) && ok;
        }
    }
    return (stateOk && ok && failures == 0 && toggleFailures == 0) ? 0 : 1;
}
