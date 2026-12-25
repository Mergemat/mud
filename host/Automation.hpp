#pragma once
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <array>
#include <cstddef>

namespace juce { class AudioProcessor; }
namespace mud::host {
// Pointers borrowed from the VST3 host are valid only inside process().
using GetPoint = bool (*)(void*, int, int&, double&) noexcept;
struct ScheduledPoint {
    int id,order;
    std::int64_t start,length;
    float from,to;
    float at(std::int64_t offset) const noexcept {
        if (offset>=start+length) return std::clamp(to,0.f,1.f);
        const double t=double(offset-start)/double(length);
        return float(std::clamp((1.-t)*from+t*to,0.,1.));
    }
};
struct Lane {
    void* queue;
    GetPoint get;
    int count, id;
    double value;
    bool discrete;
    int cursor=0, last=-1, next=-1;
    double target=0;
    bool ramp=false;

    // VST3 uses a point at -1 for the previous block's last value.
    // A run of equal points can be processed together. Discrete controls
    // change at their timestamps and never pass through intermediate choices.
    float sample(int offset, int& span) noexcept {
        ramp=false;
        if (!get) {
            const auto* points=static_cast<const ScheduledPoint*>(queue);
            while (cursor<count && points[cursor].start<=offset) ++cursor;
            if (cursor<count) span=int(std::min<std::int64_t>(span,points[cursor].start-offset));
            if (!cursor) return float(value);
            const auto& event=points[cursor-1];
            if (offset<event.start+event.length && event.from!=event.to) {
                ramp=true;
                span=int(std::min<std::int64_t>(span,event.start+event.length-offset));
            }
            return event.at(offset);
        }
        while (next <= offset) {
            if (next >= 0) { last=next; value=target; }
            next=-1;
            while (cursor<count) {
                int frame;
                double v;
                if (!get(queue,cursor++,frame,v) || frame<0 || frame<last || !std::isfinite(v)) continue;
                next=frame;
                target=std::clamp(v,0.,1.);
                break;
            }
            if (next<0) return float(value);
        }
        if (discrete || value==target) {
            span=std::min(span,next-offset);
            return float(value);
        }
        ramp=true;
        span=std::min(span,next-offset);
        return float(value + (target-value)*((double(offset)-last)/(double(next)-last)));
    }
};

template<std::size_t N>
struct Automation {
    std::array<Lane,N> lanes{};
    std::size_t size=0;
    // A ramp is sampled in host-normalised space before the control's own
    // skew/log/step conversion. Never interpolate the converted endpoints.
    static constexpr int chunk=64;
    std::array<float,N*chunk> rows {};
    template<class Convert>
    const float* read(std::array<float,N>& values, int offset, int& span, Convert convert) noexcept {
        bool moving=false;
        for (std::size_t j=0; j<size; ++j) {
            auto& lane=lanes[j];
            const auto i=std::size_t(lane.id);
            values[i]=convert(i,lane.sample(offset,span));
            moving |= lane.ramp;
        }
        if (!moving || span==1) return values.data();
        span=std::min(span,chunk);
        for (int k=0; k<span; ++k) {
            auto* row=rows.data()+std::size_t(k)*N;
            std::copy(values.begin(),values.end(),row);
            if (!k) continue;
            for (std::size_t j=0; j<size; ++j) {
                auto& lane=lanes[j];
                if (!lane.ramp) continue;
                int remaining=span-k;
                const auto i=std::size_t(lane.id);
                row[i]=convert(i,lane.sample(offset+k,remaining));
            }
        }
        return rows.data();
    }
    void push(Lane lane) noexcept {
        if (lane.id>=0 && std::size_t(lane.id)<N && lane.count>0 && size<N)
            lanes[size++]=lane;
    }
};
void attach(juce::AudioProcessor&, int, void*, int, GetPoint) noexcept;
void detach(juce::AudioProcessor&) noexcept;
struct QueueLifetime {
    juce::AudioProcessor& processor;
    ~QueueLifetime() { detach(processor); }
};
}
