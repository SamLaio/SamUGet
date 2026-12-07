use eframe::egui::{self, Pos2, Response, Shape, Stroke, Ui};

pub(super) enum Action {
    Add,
    Start,
    Folder,
    File,
    Refresh,
    ClearCompleted,
    Floating,
    Settings,
}

impl Action {
    pub(super) fn button(self, ui: &mut Ui, enabled: bool) -> Response {
        let (label, paths): (&str, &[&[(f32, f32)]]) = match self {
            Self::Add => (
                "新增下載",
                &[&[(4., 10.), (16., 10.)], &[(10., 4.), (10., 16.)]],
            ),
            Self::Start => ("開始下載", &[&[(5., 3.), (16., 10.), (5., 17.), (5., 3.)]]),
            Self::Folder => (
                "開啟檔案位置",
                &[
                    &[
                        (3., 6.),
                        (3., 4.),
                        (8., 4.),
                        (10., 6.),
                        (17., 6.),
                        (17., 9.),
                    ],
                    &[
                        (3., 6.),
                        (3., 16.),
                        (16., 16.),
                        (19., 9.),
                        (7., 9.),
                        (3., 16.),
                    ],
                ],
            ),
            Self::File => (
                "開啟檔案",
                &[
                    &[(8., 3.), (4., 3.), (4., 17.), (16., 17.), (16., 12.)],
                    &[(9., 11.), (16., 4.)],
                    &[(11., 4.), (16., 4.), (16., 9.)],
                ],
            ),
            Self::Refresh => (
                "重新整理",
                &[
                    &[
                        (16.5, 8.),
                        (14.8, 5.),
                        (12., 3.5),
                        (8.5, 3.5),
                        (5.5, 5.),
                        (3.7, 8.5),
                        (3.7, 12.),
                        (5.6, 15.3),
                        (9., 16.7),
                        (12.5, 16.4),
                        (15.4, 14.6),
                    ],
                    &[(12., 8.), (16.5, 8.), (16.5, 3.5)],
                ],
            ),
            Self::Floating => (
                "顯示或隱藏浮動圖示",
                &[
                    &[(3., 4.), (17., 4.), (17., 16.), (3., 16.), (3., 4.)],
                    &[(7., 11.), (13., 11.), (13., 14.), (7., 14.), (7., 11.)],
                ],
            ),
            Self::ClearCompleted => (
                "刪除任務選單",
                &[
                    &[(3., 5.), (17., 5.)],
                    &[(7., 5.), (7., 3.), (13., 3.), (13., 5.)],
                    &[(5., 5.), (6., 17.), (14., 17.), (15., 5.)],
                    &[(8.5, 8.), (8.5, 14.)],
                    &[(11.5, 8.), (11.5, 14.)],
                ],
            ),
            Self::Settings => (
                "設定",
                &[
                    &[(3., 5.), (17., 5.)],
                    &[(3., 10.), (17., 10.)],
                    &[(3., 15.), (17., 15.)],
                    &[(7., 3.), (7., 7.)],
                    &[(13., 8.), (13., 12.)],
                    &[(9., 13.), (9., 17.)],
                ],
            ),
        };
        let response = ui.add_enabled(
            enabled,
            egui::Button::new("").min_size(egui::vec2(36., 34.)),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        let color = if enabled {
            ui.style().interact(&response).text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let origin = response.rect.center() - egui::vec2(10., 10.);
        for path in paths {
            let points = path
                .iter()
                .map(|&(x, y)| Pos2::new(origin.x + x, origin.y + y))
                .collect();
            ui.painter()
                .add(Shape::line(points, Stroke::new(1.7, color)));
        }
        response.on_hover_text(label)
    }
}
