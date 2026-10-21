import { createApp } from "vue";
import App from "./App.vue";
import { locale, setLocale } from "./i18n";
import "./style.css";

setLocale(locale.value);
createApp(App).mount("#app");
