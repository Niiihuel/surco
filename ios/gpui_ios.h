#ifndef GPUI_IOS_H
#define GPUI_IOS_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void *surco_ios_start(const char *data_dir);
void surco_ios_keyboard_changed(float bottom_inset);
void *gpui_ios_get_window(void);
bool gpui_ios_request_frame(void *window_ptr);
void gpui_ios_set_frame_waker(void *window_ptr, void (*waker)(void *context), void *context);
void gpui_ios_will_enter_foreground(void *app_ptr);
void gpui_ios_did_become_active(void *app_ptr);
void gpui_ios_will_resign_active(void *app_ptr);
void gpui_ios_did_enter_background(void *app_ptr);
void gpui_ios_will_terminate(void *app_ptr);
void gpui_ios_handle_open_url(void *url_ptr);

#ifdef __cplusplus
}
#endif

#endif /* GPUI_IOS_H */
