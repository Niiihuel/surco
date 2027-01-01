#include "TitleBar.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Application/WindowScene.h"
#include "Morphglass/Views/ShapeView/ShapeView.h"
#include <SDL3/SDL.h>
#include <algorithm>
#include <array>
#include <windows.h>
#include <windowsx.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <shellapi.h>

using namespace morphglass;

namespace music {
namespace {

// As large as the system's, whose pictures take 10 of them.
constexpr double buttonWidth = 46;
constexpr double glyphSide = 10;
// From the left. Windows knows them by these, and shows its layouts over the second one.
constexpr std::array<LRESULT, 3> places{HTMINBUTTON, HTMAXBUTTON, HTCLOSE};

// Not in the headers of before Windows 11, and older systems refuse them.
constexpr DWORD darkMode = 20;
constexpr DWORD cornerPreference = 33;
constexpr int roundCorners = 2;

struct TitleBar {
    HWND handle = nullptr;
    // The round corners of Windows 11, which its buttons have too.
    bool isRound = false;
    std::weak_ptr<WindowScene> scene;
    std::shared_ptr<Window> strip;
    std::array<std::shared_ptr<View>, 3> buttons;
    std::array<std::shared_ptr<ShapeView>, 3> glyphs;
    bool isActive = true;
    bool isZoomed = false;
    LRESULT hovered = 0;
    LRESULT pressed = 0;

    double scale() const {
        return GetDpiForWindow(handle) / 96.0;
    }

    static bool isButton(LRESULT place) {
        return std::find(places.begin(), places.end(), place) != places.end();
    }

    // What is under a place of the screen.
    LRESULT hit(POINT point) const {
        RECT area;
        GetClientRect(handle, &area);
        ScreenToClient(handle, &point);
        const int edge = frameEdge(handle);
        if (point.y < edge && !IsZoomed(handle)) {
            return point.x < edge ? HTTOPLEFT : point.x >= area.right - edge ? HTTOPRIGHT : HTTOP;
        }
        if (point.y >= titleBarHeight * scale()) {
            return HTCLIENT;
        }
        const double left = area.right - places.size() * buttonWidth * scale();
        return point.x < left ? HTCAPTION : places[std::min<size_t>((point.x - left) / (buttonWidth * scale()), places.size() - 1)];
    }

    static int frameEdge(HWND handle) {
        const UINT dpi = GetDpiForWindow(handle);
        return GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
    }

    void point(LRESULT place) {
        if (!(GetKeyState(VK_LBUTTON) & 0x8000)) {
            pressed = 0;
        }
        if (std::exchange(hovered, isButton(place) ? place : 0) != hovered) {
            update();
        }
    }

    void layout() {
        RECT area;
        if (!strip || !GetClientRect(handle, &area) || area.right == 0) {
            return;
        }
        const double width = places.size() * buttonWidth;
        strip->setFrame({area.right / scale() - width, 0, width, titleBarHeight});
        if (std::exchange(isZoomed, IsZoomed(handle)) != isZoomed) {
            glyphs[1]->setShape(middleShape());
        }
    }

    // The colors, which are those of Windows 11.
    void update() {
        const auto shown = scene.lock();
        if (!strip || !shown) {
            return;
        }
        const auto style = shown->preferredStatusBarStyle();
        const bool dark = style == StatusBarStyle::Default ? shown->traitCollection().userInterfaceStyle == UserInterfaceStyle::Dark
                                                           : style == StatusBarStyle::LightContent;
        const BOOL darkFrame = dark;
        DwmSetWindowAttribute(handle, darkMode, &darkFrame, sizeof(darkFrame));
        const double ink = dark ? 1 : 0;
        for (size_t i = 0; i < places.size(); ++i) {
            const bool lit = hovered == places[i];
            const bool held = lit && pressed == places[i];
            const bool closes = places[i] == HTCLOSE;
            buttons[i]->setBackgroundColor(
                !lit     ? Color::clear()
                : closes ? Color(196 / 255.0, 43 / 255.0, 28 / 255.0, held ? 0.9 : 1)
                         : Color(ink, ink, ink, held ? 0.06 : 0.1)
            );
            const double color = lit && closes ? 1 : ink;
            glyphs[i]->setStroke(Color(color, color, color, lit || isActive ? held ? 0.7 : 1 : 0.4));
        }
        // What Windows tells of its frame does not wake the loop by itself.
        SDL_Event event{};
        event.type = SDL_EVENT_USER;
        SDL_PushEvent(&event);
    }

    // To make the window as large as the screen, or as it was.
    Shape middleShape() const {
        const double radius = isRound ? 1.5 : 0;
        return Shape::custom(isZoomed ? "Restore" : "Maximize", [radius, zoomed = isZoomed](lightmorph::Rect rect, const std::vector<double> &) {
            const auto square = [radius](double x, double y, double side) {
                return Shape::roundedRectangle(radius, lightmorph::CornerCurve::Circular).path({x, y, side, side});
            };
            const double x = rect.origin.x + 0.5;
            const double y = rect.origin.y + 0.5;
            if (!zoomed) {
                return square(x, y, glyphSide - 1);
            }
            auto path = square(x, y + 2, glyphSide - 3);
            // Of the one behind, only what is seen.
            path.moveToPoint({x + 2, y});
            path.addLineToPoint({x + glyphSide - 1 - radius, y});
            path.addQuadCurveToPoint({x + glyphSide - 1, y + radius}, {x + glyphSide - 1, y});
            path.addLineToPoint({x + glyphSide - 1, y + glyphSide - 3});
            return path;
        });
    }
};

// The app has one window, which lives as long as it does.
TitleBar &titleBar() {
    static TitleBar bar;
    return bar;
}

// A maximized window goes past the screen as far as its edge. It also covers a taskbar that hides, which then only comes
// back if the window leaves it a line.
void fitToScreen(HWND handle, RECT &area) {
    area.top += TitleBar::frameEdge(handle);
    MONITORINFO screen{.cbSize = sizeof(screen)};
    if (!GetMonitorInfoW(MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST), &screen)) {
        return;
    }
    const auto hides = [&](UINT edge) {
        APPBARDATA bar{.cbSize = sizeof(bar), .uEdge = edge, .rc = screen.rcMonitor};
        return SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &bar) != 0;
    };
    area.left += hides(ABE_LEFT);
    area.top += hides(ABE_TOP);
    area.right -= hides(ABE_RIGHT);
    area.bottom -= hides(ABE_BOTTOM);
}

LRESULT CALLBACK handle(HWND window, UINT message, WPARAM first, LPARAM second, UINT_PTR, DWORD_PTR) {
    auto &bar = titleBar();
    switch (message) {
        case WM_NCCALCSIZE: {
            if (!first) {
                break;
            }
            // The system takes its part of every side, and gives back that of the title bar.
            auto &area = reinterpret_cast<NCCALCSIZE_PARAMS *>(second)->rgrc[0];
            const LONG top = area.top;
            DefWindowProcW(window, message, first, second);
            area.top = top;
            if (IsZoomed(window)) {
                fitToScreen(window, area);
            }
            return 0;
        }
        case WM_NCHITTEST: {
            const LRESULT place = DefWindowProcW(window, message, first, second);
            return place == HTCLIENT ? bar.hit({GET_X_LPARAM(second), GET_Y_LPARAM(second)}) : place;
        }
        case WM_NCMOUSEMOVE: {
            TRACKMOUSEEVENT leaves{.cbSize = sizeof(leaves), .dwFlags = TME_LEAVE | TME_NONCLIENT, .hwndTrack = window};
            TrackMouseEvent(&leaves);
            bar.point(static_cast<LRESULT>(first));
            break;
        }
        case WM_NCMOUSELEAVE:
        case WM_MOUSEMOVE:
            bar.point(0);
            break;
        // The system would draw its own over these.
        case WM_NCLBUTTONDOWN:
        case WM_NCLBUTTONDBLCLK:
            if (!TitleBar::isButton(static_cast<LRESULT>(first))) {
                break;
            }
            bar.pressed = bar.hovered = static_cast<LRESULT>(first);
            bar.update();
            return 0;
        case WM_NCLBUTTONUP: {
            const auto place = static_cast<LRESULT>(first);
            if (!TitleBar::isButton(place)) {
                break;
            }
            if (std::exchange(bar.pressed, 0) == place) {
                const WPARAM command = place == HTCLOSE ? SC_CLOSE : place == HTMINBUTTON ? SC_MINIMIZE : IsZoomed(window) ? SC_RESTORE : SC_MAXIMIZE;
                PostMessageW(window, WM_SYSCOMMAND, command, second);
            }
            bar.update();
            return 0;
        }
        case WM_ACTIVATE:
            bar.isActive = LOWORD(first) != WA_INACTIVE;
            bar.update();
            break;
        // Before SDL, which draws.
        case WM_WINDOWPOSCHANGED:
            bar.layout();
            break;
        case WM_NCDESTROY:
            RemoveWindowSubclass(window, handle, 0);
            break;
    }
    return DefSubclassProc(window, message, first, second);
}

} // namespace

void extendIntoTitleBar(SDL_Window *window) {
    auto &bar = titleBar();
    bar.handle = static_cast<HWND>(SDL_GetPointerProperty(SDL_GetWindowProperties(window), SDL_PROP_WINDOW_WIN32_HWND_POINTER, nullptr));
    if (!bar.handle || !SetWindowSubclass(bar.handle, handle, 0, 0)) {
        return;
    }
    bar.isRound = SUCCEEDED(DwmSetWindowAttribute(bar.handle, cornerPreference, &roundCorners, sizeof(roundCorners)));
    SetWindowPos(bar.handle, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
}

void addTitleBarButtons(SDLHost &host) {
    auto &bar = titleBar();
    bar.scene = host.windowScene();
    bar.strip = std::make_shared<Window>();
    bar.strip->setWindowLevel(Window::AlertLevel + 1);
    // Windows says what happens there.
    bar.strip->setUserInteractionEnabled(false);
    const auto lines = [](std::string name, std::vector<std::array<lightmorph::path::Vec2, 2>> ends) {
        return Shape::custom(std::move(name), [ends = std::move(ends)](lightmorph::Rect rect, const std::vector<double> &) {
            lightmorph::Path path;
            for (const auto &[from, to] : ends) {
                path.moveToPoint({rect.origin.x + from.x, rect.origin.y + from.y});
                path.addLineToPoint({rect.origin.x + to.x, rect.origin.y + to.y});
            }
            return path;
        });
    };
    const std::array shapes{lines("Minimize", {{{{0, 5.5}, {10, 5.5}}}}), bar.middleShape(), lines("Close", {{{{0, 0}, {10, 10}}}, {{{10, 0}, {0, 10}}}})};
    for (size_t i = 0; i < places.size(); ++i) {
        bar.buttons[i] = std::make_shared<View>();
        bar.buttons[i]->setFrame({i * buttonWidth, 0, buttonWidth, titleBarHeight});
        bar.glyphs[i] = ShapeView::create(shapes[i], std::nullopt);
        bar.glyphs[i]->setFrame({(buttonWidth - glyphSide) / 2, (titleBarHeight - glyphSide) / 2, glyphSide, glyphSide});
        bar.buttons[i]->addSubview(bar.glyphs[i]);
        bar.strip->addSubview(bar.buttons[i]);
    }
    host.windowScene()->addWindow(bar.strip);
    bar.strip->setHidden(false);
    host.windowScene()->setStatusBarAppearanceHandler([] { titleBar().update(); });
    bar.layout();
    bar.update();
}

} // namespace music
