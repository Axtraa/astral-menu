#version 330
uniform sampler2D InSampler;
layout(std140) uniform HorizonModEffect { vec4 Cue; };
layout(location = 0) in vec2 texCoord;
layout(location = 0) out vec4 fragColor;
void main() {
    vec4 c = texture(InSampler, texCoord);
    fragColor = vec4(pow(c.rgb, vec3(Cue.x)), c.a);
}
