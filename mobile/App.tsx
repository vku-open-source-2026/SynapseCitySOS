// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import React, { useCallback, useEffect, useState } from 'react';
import { ActivityIndicator, BackHandler, Platform, StyleSheet, Text, TouchableOpacity, View } from 'react-native';
import { SafeAreaProvider, SafeAreaView } from 'react-native-safe-area-context';
import { StatusBar } from 'expo-status-bar';
import * as Linking from 'expo-linking';
import * as Notifications from 'expo-notifications';
import { QueryClient, QueryClientProvider, useQuery, useQueryClient } from '@tanstack/react-query';
import { colors } from './src/lib/format';
import { defaultSettings, loadSettings, saveSettings, type AppSettings } from './src/lib/storage';
import { parseDeepLink, type AppRoute, type AppRouteName } from './src/lib/deepLink';
import { AuthProvider, useAuth } from './src/store/auth';
import { useLocation } from './src/hooks/useLocation';
import {
  useActiveHazards,
  useFeedStatus,
  useHazards,
  useNearbyHazards,
  usePublicEvents,
  useShelters,
  useSosWidgetSync,
} from './src/hooks/useSosData';
import { useSosNotifications } from './src/hooks/useSosNotifications';
import { useConnection, usePublicSnapshot } from './src/hooks/usePublicSnapshot';
import { useHazardStream } from './src/hooks/useHazardStream';
import { sosApi } from './src/api/sos';
import { HomeScreen } from './src/screens/HomeScreen';
import { MapScreen } from './src/screens/MapScreen';
import { AlertsScreen } from './src/screens/AlertsScreen';
import { SheltersScreen } from './src/screens/SheltersScreen';
import { EmergencyScreen } from './src/screens/EmergencyScreen';
import { AccountScreen } from './src/screens/AccountScreen';
import { SettingsScreen } from './src/screens/SettingsScreen';
import { HazardDetailScreen } from './src/screens/HazardDetailScreen';
import { EventDetailScreen } from './src/screens/EventDetailScreen';
import { WidgetHelpScreen } from './src/screens/WidgetHelpScreen';
import { TabBar } from './src/components/TabBar';
import { PreviewLink } from './src/components/PreviewLink';
import { PublicDataNotice } from './src/components/PublicDataNotice';

if (Platform.OS !== 'web') Notifications.setNotificationHandler({
  handleNotification: async () => ({
    shouldShowBanner: true,
    shouldShowList: true,
    shouldPlaySound: true,
    shouldSetBadge: false,
  }),
});

const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: 1, staleTime: 30_000, refetchOnWindowFocus: 'always', refetchOnReconnect: 'always' },
  },
});

const startTab = 'map';
const tabRoutes: AppRouteName[] = [startTab, 'alerts', 'shelters', 'home', 'account'];

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <SafeAreaProvider>
        <AuthProvider>
          <StatusBar style="dark" />
          <AppShell />
        </AuthProvider>
      </SafeAreaProvider>
    </QueryClientProvider>
  );
}

function AppShell() {
  const { loading: authLoading } = useAuth();
  const queryClientInstance = useQueryClient();
  const [settings, setSettings] = useState<AppSettings>(defaultSettings);
  const [settingsLoading, setSettingsLoading] = useState(true);
  const [tab, setTab] = useState<AppRouteName>(startTab);
  const [stack, setStack] = useState<AppRoute[]>([{ name: startTab }]);
  const locationState = useLocation();

  const connection = useConnection();
  const feedQuery = useFeedStatus();
  const hazardsQuery = useHazards();
  const eventsQuery = usePublicEvents();
  const sheltersQuery = useShelters(locationState.location);
  const mapConfigQuery = useQuery({
    queryKey: ['sos', 'map-config'],
    queryFn: sosApi.getMapConfig,
    staleTime: 10 * 60_000,
    retry: 1,
  });
  const hazards = usePublicSnapshot('hazards', hazardsQuery, connection, 150);
  const events = usePublicSnapshot('events', eventsQuery, connection, 100);
  const shelters = usePublicSnapshot('shelters', sheltersQuery, connection, 50);
  const feed = !connection.offline && !feedQuery.isError &&
    feedQuery.dataUpdatedAt >= connection.verifiedAfter && !hazards.stale ? feedQuery.data : undefined;
  const activeHazards = useActiveHazards(hazards.data);
  const nearby = useNearbyHazards(activeHazards, locationState.location, 100_000);
  const stream = useHazardStream(Platform.OS !== 'web' && !connection.offline);

  useEffect(() => {
    loadSettings().then(setSettings).finally(() => setSettingsLoading(false));
  }, []);

  const online = !connection.offline && feed !== undefined;
  useSosWidgetSync(locationState.location, hazards.stale || events.stale || !feed ? undefined : activeHazards, events.data, feed);
  useSosNotifications(hazards.stale || !feed ? undefined : hazards.data, settings);

  const updateSettings = useCallback((next: AppSettings) => {
    setSettings(next);
    saveSettings(next).catch(() => undefined);
  }, []);

  const refreshAll = useCallback(() => {
    void queryClientInstance.refetchQueries({
      queryKey: ['sos'],
      type: 'active',
      predicate: (query) => query.queryKey[1] !== 'responder',
    }, { cancelRefetch: false });
  }, [queryClientInstance]);

  const readPreviewRoute = useCallback(() => {
    const path = window.location.hash.replace(/^#\/?/, '');
    const tabName = tabRoutes.find((name) => name === path);
    const route = tabName ? { name: tabName } : parseDeepLink(`synapsecitysos://${path}`);
    const next = route ?? { name: startTab };
    if (tabRoutes.includes(next.name)) {
      setTab(next.name);
      setStack([next]);
    } else {
      setTab(startTab);
      setStack([{ name: startTab }, next]);
    }
  }, []);

  const openPreviewRoute = useCallback((route: AppRoute, replace = false) => {
    const segment = route.name === 'widget-help' ? 'widget' : route.name === 'emergency' ? 'sos' : route.name;
    const value = Object.values(route.params ?? {})[0];
    const hash = `#/${segment}${value ? '/' + encodeURIComponent(value) : ''}`;
    if (replace) window.history.replaceState(null, '', hash);
    else if (window.location.hash !== hash) window.history.pushState({ synapsePreview: true }, '', hash);
    readPreviewRoute();
  }, [readPreviewRoute]);

  const navigate = useCallback((route: AppRoute) => {
    if (Platform.OS === 'web') return openPreviewRoute(route);
    setStack((current) => [...current, route]);
  }, [openPreviewRoute]);
  const goTab = useCallback((route: AppRouteName) => {
    if (Platform.OS === 'web') return openPreviewRoute({ name: route });
    setTab(route);
    setStack([{ name: route }]);
  }, [openPreviewRoute]);
  const goBack = useCallback(() => {
    if (Platform.OS === 'web') {
      if (window.history.state?.synapsePreview) window.history.back();
      else openPreviewRoute({ name: startTab }, true);
      return;
    }
    setStack((current) => {
      if (current.length > 1) return current.slice(0, -1);
      if (tab !== startTab) {
        setTab(startTab);
        return [{ name: startTab }];
      }
      return current;
    });
  }, [tab, openPreviewRoute]);

  useEffect(() => {
    if (Platform.OS === 'web') {
      readPreviewRoute();
      window.addEventListener('popstate', readPreviewRoute);
      window.addEventListener('hashchange', readPreviewRoute);
      return () => {
        window.removeEventListener('popstate', readPreviewRoute);
        window.removeEventListener('hashchange', readPreviewRoute);
      };
    }
    const handleUrl = (url: string | null) => {
      const route = parseDeepLink(url);
      if (!route) return;
      if (tabRoutes.includes(route.name)) goTab(route.name);
      else setStack((current) => [...current, route]);
    };
    Linking.getInitialURL().then(handleUrl).catch(() => undefined);
    const subscription = Linking.addEventListener('url', (event) => handleUrl(event.url));
    return () => subscription.remove();
  }, [goTab, readPreviewRoute]);

  useEffect(() => {
    if (Platform.OS === 'web') return;
    const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
      if (stack.length > 1) {
        setStack((current) => current.slice(0, -1));
        return true;
      }
      if (tab !== startTab) {
        setTab(startTab);
        setStack([{ name: startTab }]);
        return true;
      }
      return false;
    });
    return () => subscription.remove();
  }, [stack.length, tab]);

  const current: AppRoute = stack[stack.length - 1] ?? { name: startTab };
  const tabVisible = tabRoutes.includes(current.name);
  const selectedHazard = current.params?.id
    ? hazards.data?.find((hazard) => hazard.id === current.params?.id)
    : undefined;
  const selectedEvent = current.params?.id
    ? (events.data ?? []).find((event) => event.id === current.params?.id)
    : undefined;

  if (authLoading || settingsLoading) {
    return (
      <View style={styles.loading}>
        <ActivityIndicator color={colors.primary} size="large" />
        <Text style={styles.loadingText}>SynapseSOS</Text>
      </View>
    );
  }

  const content = (() => {
    switch (current.name) {
      case 'home':
        return (
          <HomeScreen
            location={locationState.location}
            hazards={activeHazards}
            events={events.data ?? []}
            nearby={nearby}
            feed={feed}
            online={online}
            streamState={connection.offline ? 'offline' : stream.state}
            hazardStale={hazards.stale}
            hasHazards={hazards.data !== undefined}
            eventStale={events.stale}
            refreshing={hazardsQuery.isFetching || feedQuery.isFetching}
            onRefresh={refreshAll}
            navigate={navigate}
            onTab={goTab}
          />
        );
      case 'map':
        return (
          <MapScreen
            location={locationState.location}
            hazards={activeHazards}
            events={events.data ?? []}
            shelters={shelters.data ?? []}
            nearby={nearby}
            mapConfig={mapConfigQuery.data}
            offline={connection.offline}
            hasHazards={hazards.data !== undefined}
            shelterStale={shelters.stale}
            onOpenShelters={() => goTab('shelters')}
            eventStale={events.stale}
            navigate={navigate}
          />
        );
      case 'alerts':
        return (
          <AlertsScreen
            hazards={hazards.stale ? hazards.data ?? [] : activeHazards}
            stale={hazards.stale}
            hasSnapshot={hazards.data !== undefined}
            feed={feed}
            loading={hazardsQuery.isLoading}
            error={hazardsQuery.error ? 'Không tải được danh sách cảnh báo.' : null}
            onRetry={refreshAll}
            onRefreshStatus={() => feedQuery.refetch().catch(() => undefined)}
            navigate={navigate}
          />
        );
      case 'shelters':
        return (
          <SheltersScreen
            location={locationState.location}
            shelters={shelters.data ?? []}
            stale={shelters.stale}
            offline={connection.offline}
            hasSnapshot={shelters.data !== undefined}
            loading={sheltersQuery.isLoading}
            error={sheltersQuery.error ? 'Không tải được nơi trú ẩn gần bạn.' : null}
            mapConfig={mapConfigQuery.data}
            onRetry={() => sheltersQuery.refetch().catch(() => undefined)}
          />
        );
      case 'emergency':
        return (
          <EmergencyScreen
            location={locationState.location}
            events={events.data ?? []}
            nearby={nearby}
            navigate={navigate}
            onBack={goBack}
          />
        );
      case 'account':
        if (Platform.OS === 'web') return <PreviewLink title="Tài khoản" label="Mở workspace SynapseDX"
          url="https://synapsedx.sbs/workspace" onBack={goBack} />;
        return <AccountScreen navigate={navigate} onBack={goBack} />;
      case 'settings':
        return (
          <SettingsScreen
            settings={settings}
            onChange={updateSettings}
            location={locationState.location}
            locationState={locationState.state}
            locationMessage={locationState.message}
            onRefreshLocation={() => locationState.refresh(true).catch(() => undefined)}
            online={online}
            navigate={navigate}
            onBack={goBack}
          />
        );
      case 'hazard':
        return (
          <HazardDetailScreen
            hazard={selectedHazard}
            stale={hazards.stale}
            location={locationState.location}
            navigate={navigate}
            onBack={goBack}
          />
        );
      case 'event':
        return (
          <EventDetailScreen
            event={selectedEvent}
            navigate={navigate}
            onBack={goBack}
          />
        );
      case 'widget-help':
        return (
          <WidgetHelpScreen
            location={locationState.location}
            hazards={activeHazards}
            events={events.data ?? []}
            nearby={nearby}
            feed={feed}
            onBack={goBack}
          />
        );
      default:
        return null;
    }
  })();

  return (
    <SafeAreaView style={styles.root}>
      {(['map', 'alerts', 'home', 'hazard', 'widget-help'] as AppRouteName[]).includes(current.name) ? (
        <PublicDataNotice label="Cảnh báo" {...hazards} offline={connection.offline}
          loading={hazardsQuery.isLoading} onRefresh={refreshAll} />
      ) : null}
      {current.name === 'shelters' ? (
        <PublicDataNotice label="Nơi trú ẩn" {...shelters} offline={connection.offline}
          loading={sheltersQuery.isLoading} onRefresh={refreshAll} />
      ) : null}
      {(['event', 'emergency'] as AppRouteName[]).includes(current.name) ? (
        <PublicDataNotice label="Sự kiện" {...events} offline={connection.offline}
          loading={eventsQuery.isLoading} onRefresh={refreshAll} />
      ) : null}
      <View style={styles.content}>{content}</View>
      {tabVisible ? (
        <>
          <TabBar active={tab} onNavigate={goTab} />
          <TouchableOpacity
            style={styles.sosFab}
            onPress={() => navigate({ name: 'emergency' })}
            accessibilityLabel="Mở ứng phó khẩn cấp"
          >
            <Text style={styles.sosText}>SOS</Text>
          </TouchableOpacity>
        </>
      ) : null}
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  root: { flex: 1, backgroundColor: colors.bg },
  content: { flex: 1 },
  loading: { flex: 1, backgroundColor: colors.bg, alignItems: 'center', justifyContent: 'center', gap: 14 },
  loadingText: { color: colors.text, fontSize: 18, fontWeight: '800', letterSpacing: 0.5 },
  sosFab: {
    position: 'absolute',
    right: 18,
    bottom: 88,
    width: 62,
    height: 62,
    borderRadius: 31,
    backgroundColor: colors.primary,
    alignItems: 'center',
    justifyContent: 'center',
    borderWidth: 3,
    borderColor: colors.bg,
    shadowColor: colors.primary,
    shadowOpacity: 0.5,
    shadowRadius: 14,
    elevation: 10,
  },
  sosText: { color: '#FFF1F2', fontSize: 13, fontWeight: '900', letterSpacing: 0.5 },
});
