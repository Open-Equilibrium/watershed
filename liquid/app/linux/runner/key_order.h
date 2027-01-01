#pragma once

#include <gtk/gtk.h>

using KeyEcho = void (*)(GtkWidget*, GSource*);

void order_keys(GtkWidget* view, GtkWidget* surface, KeyEcho echo);
