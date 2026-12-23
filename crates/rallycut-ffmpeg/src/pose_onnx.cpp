// The app loads its own runtime only for Smart AI previews and exports.
#define ORT_API_MANUAL_INIT
#include <onnxruntime_cxx_api.h>
#include <dlfcn.h>
#include <cstdio>
#include <cstring>
#include <stdexcept>
#include <mutex>
#include <cstdlib>
#include <string>

namespace {
void init(const char *path) {
    // Keep the library loaded while ORT has process-wide state.
    void *lib = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!lib) throw std::runtime_error(dlerror());
    auto base = reinterpret_cast<decltype(&OrtGetApiBase)>(dlsym(lib, "OrtGetApiBase"));
    if (!base) throw std::runtime_error("Missing OrtGetApiBase");
    auto api = base()->GetApi(ORT_API_VERSION);
    if (!api) throw std::runtime_error("Incompatible ONNX Runtime");
    Ort::InitApi(api);
}

struct Detector {
    Ort::Env env{ORT_LOGGING_LEVEL_ERROR, "RallyCut"};
    Ort::Session session{nullptr};
    Ort::MemoryInfo cpu = Ort::MemoryInfo::CreateCpu(OrtArenaAllocator, OrtMemTypeDefault);

    std::string path;
    bool accelerated = false;

    Detector(const char *model, bool use_coreml) : path(model) {
        if (use_coreml) {
            try {
                create(true);
                return;
            } catch (const Ort::Exception &e) {
                fallback(e);
                return;
            }
        }
        create(false);
    }

    void create(bool coreml) {
        Ort::SessionOptions options;
        options.SetIntraOpNumThreads(3);
        options.SetInterOpNumThreads(1);
        if (coreml) {
            // The all-devices provider can crash when Metal is unavailable.
            options.AppendExecutionProvider("CoreML", {
                {"ModelFormat", "MLProgram"},
                {"MLComputeUnits", "CPUAndNeuralEngine"},
                {"RequireStaticInputShapes", "1"}
            });
        }
        session = Ort::Session(env, path.c_str(), options);
        accelerated = coreml;
        if (std::getenv("RALLYCUT_AI_STATS")) {
            std::fprintf(stderr, "Inference: %s (%s)\n",
                coreml ? "Core ML enabled, CPU + Neural Engine" : "ONNX CPU",
                path.substr(path.find_last_of('/') + 1).c_str());
        }
    }

    void fallback(const Ort::Exception &e) {
        std::fprintf(stderr, "Core ML unavailable, retrying on CPU: %.240s\n", e.what());
        create(false);
    }

    // A provider may initialize successfully but reject a graph at first use.
    // Retain the CPU session for the remaining clips in that recording.
    Ort::Value run(Ort::Value &input, const char *in, const char *out) {
        auto execute = [&]() {
            auto result = session.Run(Ort::RunOptions{nullptr}, &in, &input, 1, &out, 1);
            return std::move(result[0]);
        };
        try {
            return execute();
        } catch (const Ort::Exception &e) {
            if (!accelerated) throw;
            fallback(e);
            return execute();
        }
    }

    void ball(float *pixels, float *heatmap) {
        const int64_t shape[] = {1, 9, 216, 384};
        auto input = Ort::Value::CreateTensor<float>(cpu, pixels, 9*216*384, shape, 4);
        auto result = run(input, "frames", "heatmap");
        auto info = result.GetTensorTypeAndShapeInfo();
        if (info.GetElementType() != ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT ||
            info.GetShape() != std::vector<int64_t>{1, 216, 384})
            throw std::runtime_error("Expected TrackNet heatmap [1,216,384]");
        std::memcpy(heatmap, result.GetTensorData<float>(), 216*384*sizeof(float));
    }

    void infer(float *pixels, float *detections) {
        const int64_t shape[] = {1, 3, 480, 640};
        auto input = Ort::Value::CreateTensor<float>(cpu, pixels, 3*480*640, shape, 4);
        auto result = run(input, "images", "output0");
        auto info = result.GetTensorTypeAndShapeInfo();
        if (info.GetElementType() != ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT ||
            info.GetShape() != std::vector<int64_t>{1, 56, 6300})
            throw std::runtime_error("Expected YOLO11n pose output [1,56,6300]");
        std::memcpy(detections, result.GetTensorData<float>(), 56*6300*sizeof(float));
    }
};
}

extern "C" void *rc_pose_open(const char *lib, const char *model, bool accelerate, char *error) noexcept {
    try {
        static std::once_flag once;
        std::call_once(once, init, lib);
        return new Detector(model, accelerate);
    } catch (const std::exception &e) {
        std::snprintf(error, 512, "%s", e.what());
        return nullptr;
    }
}

extern "C" bool rc_pose_run(void *ptr, float *pixels, float *output, char *error) noexcept {
    try {
        static_cast<Detector *>(ptr)->infer(pixels, output);
        return true;
    } catch (const std::exception &e) {
        std::snprintf(error, 512, "%s", e.what());
        return false;
    }
}

extern "C" void rc_pose_close(void *ptr) noexcept { delete static_cast<Detector *>(ptr); }

extern "C" bool rc_ball_run(void *ptr, float *pixels, float *output, char *error) noexcept {
    try {
        static_cast<Detector *>(ptr)->ball(pixels, output);
        return true;
    } catch (const std::exception &e) {
        std::snprintf(error, 512, "%s", e.what());
        return false;
    }
}
