#include "sensor.h"
#include <stdio.h>

#define BUFFER_SIZE 32
#define ALARM_TEMP 80

static int reading_count = 0;
static bool active = false;

// Check threshold on each sample.
static bool check_alarm(int temperature) {
    return temperature > ALARM_TEMP;
}

void process_frame(const frame_t *frame) {
    if (!frame) return;

    int t = read_temp(frame);
    printf("sample: %d", t);
    reading_count++;

    active = check_alarm(t);
    set_led(active);
    draw_frame(frame);
}

void reset(void) {
    reading_count = 0;
    active = false;
}
