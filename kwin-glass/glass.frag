R"(#version 140
uniform sampler2D behind;
uniform vec2 size;     // of the window, in pixels of the screen
uniform vec4 body;     // the glass in it: x, y, width, height
uniform vec4 leg;      // bent around a corner of the screen it has a second part; else the same as the body
uniform vec4 bodyRound; // how round its corners are: top left, top right, bottom right, bottom left
uniform vec4 legRound;
uniform float thin;    // the narrowest part of it
uniform vec2 bend;     // the inner corner between the two
uniform float scale;
uniform float opacity;
uniform vec4 look; // what the user picked, each 0 to 1: bend, blur, shine, tint
uniform vec3 color; // of the tint

in vec2 at;
out vec4 fragColor;

// distance to the edge: negative inside
float box(vec2 p, vec4 r, vec4 round_)
{
    vec2 o = p - r.xy - r.zw * 0.5;
    vec2 side = o.y < 0.0 ? round_.xy : round_.wz;
    float radius = min(min(r.z, r.w) * 0.5, o.x < 0.0 ? side.x : side.y);
    vec2 q = abs(o) - r.zw * 0.5 + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float edge(vec2 p)
{
    float a = box(p, body, bodyRound);
    if (body == leg) {
        return a;
    }
    float b = box(p, leg, legRound);
    float melt = 26.0 * scale * smoothstep(40.0, 12.0, distance(p, bend) / scale); // rounds the inner corner, and only that
    float h = max(melt - abs(a - b), 0.0) / max(melt, 0.001);
    return min(a, b) - h * h * melt * 0.25;
}

vec3 at_(vec2 p)
{
    p = clamp(p, vec2(0.5), size - 0.5);
    return texture(behind, vec2(p.x / size.x, 1.0 - p.y / size.y)).rgb;
}

// a little out of focus: 20 or more looks around a point, on a spiral
vec3 soft(vec2 p, float blur)
{
    int n = 20 + int(blur);
    vec3 sum = at_(p);
    for (int i = 1; i < n; ++i) {
        float a = float(i) * 2.39996;
        sum += at_(p + vec2(cos(a), sin(a)) * blur * sqrt(float(i) / float(n - 1)));
    }
    return sum / float(n);
}

void main(void)
{
    float d = edge(at);
    vec2 e = vec2(1.0, 0.0);
    vec2 out_ = vec2(edge(at + e.xy) - edge(at - e.xy), edge(at + e.yx) - edge(at - e.yx));
    out_ /= max(length(out_), 0.001);

    float big = smoothstep(60.0, 110.0, thin); // drawer and menu carry text: thicker glass
    float rim = min(thin * 0.42, 22.0) * scale; // how far in from the edge it is round
    float x = clamp(-d / rim, 0.0, 1.0);
    float bend = (1.0 - sqrt(1.0 - (1.0 - x) * (1.0 - x))) * rim * 4.0 * look.x;
    float blur = mix(20.0 * look.y * look.y, 9.0 * min(look.y * 5.0, 1.0) + 17.0 * max(look.y - 0.2, 0.0), big) * scale;

    // colours part a little where the glass bends most
    vec3 c = vec3(soft(at - out_ * bend * 0.90, blur).r, soft(at - out_ * bend, blur).g, soft(at - out_ * bend * 1.10, blur).b);
    float light = dot(c, vec3(0.2126, 0.7152, 0.0722));
    c = mix(vec3(light), c, 1.15);
    c /= 1.0 + mix(0.05, 1.3, big) * light; // the brighter, the more it is dimmed, so white text shows

    c = mix(c, color, 0.75 * look.w);
    c *= 1.0 - 0.22 * light * pow(1.0 - x, 3.0); // a rounded edge is darker, which also shows it on white

    // light from the top left, that also leaves through the bottom right
    float shine = pow(abs(dot(out_, vec2(0.6, 0.8))), 2.0);
    float line = smoothstep(2.2 * scale, 0.6 * scale, -d);
    c += (1.0 - c) * line * min((0.44 + 1.36 * shine) * look.z, 1.0);
    c += (1.0 - c) * (1.0 - x) * (1.0 - x) * 0.28 * look.z * shine;
    c += (1.0 - c) * 0.03;

    float a = clamp(0.5 - d, 0.0, 1.0) * opacity;
    fragColor = vec4(clamp(c, 0.0, 1.0) * a, a);
}
)"
