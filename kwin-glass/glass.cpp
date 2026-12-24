// Draws liquid glass behind the windows of ai-notch. The notch loads this effect when its theme is "glass", and unloads it.
// KWin refuses it when it was built for another version of KWin; the notch then shows frosted glass.
#include <core/rendertarget.h>
#include <core/renderviewport.h>
#include <effect/effect.h>
#include <effect/effecthandler.h>
#include <effect/effectwindow.h>
#include <opengl/glframebuffer.h>
#include <opengl/glshader.h>
#include <opengl/glshadermanager.h>
#include <opengl/gltexture.h>
#include <opengl/glvertexbuffer.h>
#include <scene/backgroundeffectitem.h>
#include <wayland/surface.h>
#include <window.h>

#include <QDBusConnection>
#include <QVector4D>
#include <map>

using namespace KWin;

static const char *const s_vertex = R"(#version 140
uniform mat4 modelViewProjectionMatrix;
in vec2 position;
in vec2 texcoord;
out vec2 at;
void main(void)
{
    gl_Position = modelViewProjectionMatrix * vec4(position, 0.0, 1.0);
    at = texcoord;
}
)";
static const char *const s_fragment =
#include "glass.frag"
    ;

class GlassEffect : public Effect
{
    Q_OBJECT

public:
    GlassEffect()
        : m_shader(ShaderManager::instance()->generateCustomShader(ShaderTrait::MapTexture, s_vertex, s_fragment))
    {
        if (!m_shader) {
            return;
        }
        connect(effects, &EffectsHandler::windowAdded, this, &GlassEffect::add);
        connect(effects, &EffectsHandler::windowDeleted, this, [this](EffectWindow *w) {
            effects->makeOpenGLContextCurrent();
            m_panes.erase(w);
        });
        connect(effects, &EffectsHandler::viewRemoved, this, [this](RenderView *view) {
            effects->makeOpenGLContextCurrent();
            for (auto &[w, pane] : m_panes) {
                pane.behind.erase(view);
            }
        });
        QDBusConnection::sessionBus().registerObject(QStringLiteral("/AiNotchGlass"), QStringLiteral("dev.ainotch.Glass"), this, QDBusConnection::ExportScriptableSlots);
        const auto windows = effects->stackingOrder();
        for (EffectWindow *w : windows) {
            add(w);
        }
        effects->addRepaintFull();
    }

    ~GlassEffect() override
    {
        effects->makeOpenGLContextCurrent();
        m_panes.clear();
        m_shader.reset();
        effects->addRepaintFull();
    }

    bool isActive() const override
    {
        return !m_panes.empty() && !effects->isScreenLocked();
    }

    int requestedEffectChainPosition() const override
    {
        return 21; // next to KWin's own blur
    }

    bool blocksDirectScanout() const override
    {
        return false;
    }

    void prePaintScreen(ScreenPrePaintData &data) override
    {
        m_view = data.view;
        effects->prePaintScreen(data);
    }

    bool drawWindow(const RenderTarget &target, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &region, WindowPaintData &data) override
    {
        const bool moved = data.xScale() != 1 || data.yScale() != 1 || data.xTranslation() || data.yTranslation() || (mask & PAINT_WINDOW_TRANSFORMED);
        if (auto it = m_panes.find(w); it != m_panes.end() && !moved) {
            draw(target, viewport, w, region, w->opacity() * data.opacity(), it->second);
        }
        return effects->drawWindow(target, viewport, w, mask, region, data);
    }

public Q_SLOTS:
    /// How the glass looks, called by the notch: four times 0 to 100, the colour of the tint as 0xRRGGBB, and how
    /// round the corners at the edge of the screen are, 0 to 24.
    Q_SCRIPTABLE void look(uint bend, uint blur, uint shine, uint tint, uint color, uint corners)
    {
        const auto part = [](uint percent) {
            return std::min(percent, 100u) / 100.0f;
        };
        m_look = QVector4D(part(bend), part(blur), part(shine), part(tint));
        m_color = QVector3D(color >> 16 & 255, color >> 8 & 255, color & 255) / 255;
        m_corners = std::min(corners, 24u);
        for (const auto &[w, pane] : m_panes) {
            effects->addRepaint(w->frameGeometry());
        }
    }

private:
    struct Picture
    {
        std::unique_ptr<GLTexture> texture;
        std::unique_ptr<GLFramebuffer> framebuffer;
    };
    struct Pane
    {
        std::unique_ptr<BackgroundEffectItem> item; // has KWin repaint all of it when something behind it changes
        std::map<RenderView *, Picture> behind;
    };

    void add(EffectWindow *w)
    {
        // the notch and its menu; not the tooltips, which bring their own background
        const bool menu = w->isPopupWindow() && w->height() > 100;
        if (w->windowClass() != QLatin1StringView("ai-notch ai-notch") || !(w->isDock() || menu)) {
            return;
        }
        Pane &pane = m_panes[w];
        pane.item = std::make_unique<BackgroundEffectItem>(w->windowItem());
        const auto fit = [this, w]() {
            if (auto it = m_panes.find(w); it != m_panes.end()) {
                it->second.item->setEffectBoundingRect(RectF(QPointF(), w->size()));
            }
        };
        connect(w, &EffectWindow::windowFrameGeometryChanged, this, fit);
        fit();
    }

    /// The parts of the window that are glass: one, or two when the notch is bent around a corner of the screen. They are
    /// where it takes clicks, as that comes together with the picture in the window.
    static std::pair<RectF, RectF> outline(EffectWindow *w)
    {
        const RectF all(QPointF(), w->size());
        const SurfaceInterface *surface = w->isDock() ? w->window()->surface() : nullptr;
        if (!surface) {
            return {all, all};
        }
        const RegionF region = surface->input() & RegionF(all);
        const auto rects = region.rects();
        if (rects.size() == 1) {
            return {rects[0], rects[0]};
        }
        if (rects.size() != 2) {
            return {all, all};
        }
        // cut in two from left to right: the wide one is whole, the other goes on behind it
        const bool first = rects[0].width() > rects[1].width();
        const RectF body = rects[first ? 0 : 1], rest = rects[first ? 1 : 0], both = region.boundingRect();
        return {body, RectF(rest.x(), both.y(), rest.width(), both.height())};
    }

    void draw(const RenderTarget &target, const RenderViewport &viewport, EffectWindow *w, const Region &region, qreal opacity, Pane &pane)
    {
        const Rect all = w->frameGeometry().rounded();
        const Rect device = viewport.mapToDeviceCoordinates(RectF(all)).rounded();
        const Region dirty = region == Region::infinite() ? Region(device) : region & device;
        if (dirty.isEmpty() || device.isEmpty()) {
            return;
        }
        Picture &picture = pane.behind[m_view];
        const GLenum format = target.texture() ? target.texture()->internalFormat() : GL_RGBA8;
        if (!picture.texture || picture.texture->size() != device.size() || picture.texture->internalFormat() != format) {
            picture.framebuffer.reset();
            picture.texture = GLTexture::allocate(format, device.size());
            if (!picture.texture) {
                return;
            }
            picture.texture->setFilter(GL_LINEAR);
            picture.texture->setWrapMode(GL_CLAMP_TO_EDGE);
            picture.framebuffer = std::make_unique<GLFramebuffer>(picture.texture.get());
            if (!picture.framebuffer->valid()) {
                picture = {};
                return;
            }
        }
        picture.framebuffer->blitFromRenderTarget(target, viewport, all, Rect(QPoint(), device.size()));

        GLVertexBuffer *vbo = GLVertexBuffer::streamingBuffer();
        vbo->reset();
        vbo->setAttribLayout(std::span(GLVertexBuffer::GLVertex2DLayout), sizeof(GLVertex2D));
        const auto rects = dirty.rects();
        const auto map = vbo->map<GLVertex2D>(rects.size() * 6);
        if (!map) {
            return;
        }
        size_t i = 0;
        for (const Rect &rect : rects) {
            const float x0 = rect.x(), y0 = rect.y(), x1 = x0 + rect.width(), y1 = y0 + rect.height();
            for (const QVector2D p : {QVector2D(x0, y0), QVector2D(x1, y1), QVector2D(x0, y1), QVector2D(x0, y0), QVector2D(x1, y0), QVector2D(x1, y1)}) {
                (*map)[i++] = GLVertex2D{.position = p, .texcoord = p - QVector2D(device.topLeft())};
            }
        }
        vbo->unmap();

        const float scale = viewport.scale();
        const float width = device.width(), height = device.height();
        ShaderManager::instance()->pushShader(m_shader.get());
        m_shader->setUniform(GLShader::Mat4Uniform::ModelViewProjectionMatrix, viewport.projectionMatrix());
        m_shader->setUniform("size", QVector2D(width, height));
        const auto [body, leg] = outline(w);
        const auto pixels = [scale](const RectF &r) {
            return QVector4D(r.x(), r.y(), r.width(), r.height()) * scale;
        };
        const RectF screen = w->isDock() && w->screen() ? RectF(w->screen()->geometry()).translated(-w->frameGeometry().topLeft()) : RectF();
        const auto part = [&](const char *name, const char *round, const RectF &r) {
            const bool any = !screen.isEmpty();
            const bool left = any && r.left() < screen.left() + 0.5, right = any && r.right() > screen.right() - 0.5;
            const bool top = any && r.top() < screen.top() + 0.5, bottom = any && r.bottom() > screen.bottom() - 0.5;
            const auto corner = [&](bool at_edge) {
                return (at_edge ? m_corners : 24) * scale;
            };
            m_shader->setUniform(round, QVector4D(corner(top || left), corner(top || right), corner(bottom || right), corner(bottom || left)));
            // square, it goes on behind the edge of the screen: no rim there
            const qreal more = m_corners ? 0 : 40;
            m_shader->setUniform(name, pixels(r.adjusted(left ? -more : 0, top ? -more : 0, right ? more : 0, bottom ? more : 0)));
        };
        part("body", "bodyRound", body);
        part("leg", "legRound", leg);
        m_shader->setUniform("thin", float(std::min({body.width(), body.height(), leg.width(), leg.height()})));
        m_shader->setUniform("bend", QVector2D(leg.x() > body.x() ? leg.x() : leg.right(), body.y() > leg.y() ? body.y() : body.bottom()) * scale);
        m_shader->setUniform("scale", scale);
        m_shader->setUniform("opacity", float(opacity));
        m_shader->setUniform("look", m_look);
        m_shader->setUniform("color", m_color);
        picture.texture->bind();
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        vbo->bindArrays();
        vbo->draw(GL_TRIANGLES, 0, i);
        vbo->unbindArrays();
        glDisable(GL_BLEND);
        picture.texture->unbind();
        ShaderManager::instance()->popShader();
    }

    std::unique_ptr<GLShader> m_shader;
    std::map<EffectWindow *, Pane> m_panes;
    RenderView *m_view = nullptr;
    QVector4D m_look{0.5, 0.2, 0.5, 0};
    QVector3D m_color;
    int m_corners = 24;
};

KWIN_EFFECT_FACTORY_SUPPORTED(GlassEffect, "metadata.json", return effects->isOpenGLCompositing();)

#include "glass.moc"
