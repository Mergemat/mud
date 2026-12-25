// Exercise both host queue formats without requiring a plugin SDK.
#include "../host/Automation.hpp"
#include <cassert>
#include <utility>

using namespace mud::host;
using Point = std::pair<int,double>;
static bool readPoint(void* p, int index, int& offset, double& value) noexcept {
    const auto point = static_cast<const Point*>(p)[index];
    offset=point.first;
    value=point.second;
    return true;
}

int main() {
    Point continuous[] {{127,1.0}, {159,0.5}};
    Point discrete[] {{32,1.0}, {130,0.0}};
    ScheduledPoint au[] {{2,0,16,80,1.f,0.f}, {2,1,144,0,0.f,0.25f}};
    Automation<4> automation;
    automation.push({continuous,readPoint,2,0,0.,false});
    automation.push({discrete,readPoint,2,1,0.,true});
    automation.push({au,nullptr,2,2,0.,false});
    std::array<float,4> values {0.f,0.f,0.f,0.375f};
    int calls=0;
    for (int offset=0; offset<192; ) {
        int span=192-offset;
        const auto* rows=automation.read(values,offset,span,[](size_t id, float v) {
            return id==0 ? v*v : v;
        });
        assert(span>0 && span<=192-offset);
        if (rows!=values.data()) assert(span<=automation.chunk);
        for (int i=0;i<span;++i) {
            const auto* row=rows+(rows==values.data() ? 0 : i*values.size());
            const int k=offset+i;
            const float v=k<128 ? float(k+1)/128.f : k<160 ? 1.f-float(k-127)/64.f : 0.5f;
            assert(row[0]==v*v);
            assert(row[1]==float(k>=32 && k<130));
            assert(row[2]==(k<16 ? 0.f : k<144 ? au[0].at(k) : 0.25f));
            assert(row[3]==0.375f);
        }
        offset+=span;
        ++calls;
    }
    assert(calls<16);
}
