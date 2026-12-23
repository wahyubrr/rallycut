#import "GeneratedPluginRegistrant.h"
#include <stdbool.h>
void * _Nonnull rc_new(int mode, double threshold, bool verify_motion);
bool rc_court(void * _Nonnull state, double left, double top, double width, double height);
void rc_free(void * _Nonnull state);
void rc_audio(void * _Nonnull state, const float * _Nonnull samples, size_t count);
bool rc_prepare(void * _Nonnull state);
void rc_frame(void * _Nonnull state, const unsigned char * _Nonnull bgra, size_t stride);
size_t rc_finish(void * _Nonnull state, double duration, size_t minimum, double gap, double before, double after, bool bridge, bool strokes);
double rc_time(void * _Nonnull state, size_t index, bool end);
